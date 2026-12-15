# Playout fix-round wording inventory (2026-12-07)

**Decided** in Usopp's m4-wording §5.1 and §5.5. The final strings live in `web/ui/wording/*.ts`, and this file records what was put forward for review. TAKE_NOT_SENT is now "TAKE not sent: noPlayout wasn't ready in time. Press TAKE again."; the other three were accepted as written.

For Usopp's wording review:

- `errors.TAKE_NOT_SENT`: `TAKE not sent: the cue didn't answer in time` when an unsent
  TAKE expires at the transport preparation bound. Marked WORDING; Usopp to confirm.
  Intentional CLEAR ALL cancellation is silent, not a cue timeout.
- `takeid.CUEING(n)`: `cueing 12…` (example), neutral while cue acknowledgement/tally is
  pending. Marked WORDING; digits have already been submitted. It never claims Preview is
  ready before authoritative tally. D6 chooses this wording provisionally.
- `playout.HOTKEYS_ICON`: `⌨`, moved from the Transport template into the wording table;
  marked WORDING. The following `Hotkeys paused while typing` sentence is unchanged.
- `setup.NDI_TOOLS_LINK`: `ndi.video/tools ↗`, verbatim UI.md text, moved into its table.
- Existing `data.PENDING(n)` is reused for the trust-operator TAKE warning after a refused
  field or the 300 ms flush bound; no new failure sentence is invented.
- Removed unused `IMPORTING`, `UNDONE` and `REDONE` inventory entries; there was no rendered
  loading/undo/redo message to change.

Design decision for Usopp (D13, DECISION(franky)): OGraf v1 supplies no default layer.
`+ Add` now targets the lowest layer in 1..20 that no other rundown item on the currently
shown channel uses, falling back to L1 when all 20 are used. Other channels do not reserve
layers. This is a default only: the existing Target dialog still edits it. No new visible
wording or layout is introduced by the rule. Unanswered Adds also reserve their chosen
layer on that channel until the edit answers (success or failure); an engine restart clears
these reservations. With only L1 occupied, two fast Adds therefore default to L2 and L3.

## 2026-12-08 (t_a9f4b920)

Both strings are provisional (WORDING: Usopp to confirm); no layout or flow change.

- `playout.ADD_FAILED(name)`: `Couldn't add ${name} to the rundown`. Error toast when
  unexpected client-side work fails during Add; the error message is a line beneath it.
  Engine refusals keep the engine's title and detail, without a second toast.
- `data.RESET_FAILED(name)`: `Couldn't reset ${name} to the graphic's defaults`. Error
  toast for a non-API exception during Reset; the error message is a line beneath it.
  API-error behaviour is unchanged.
