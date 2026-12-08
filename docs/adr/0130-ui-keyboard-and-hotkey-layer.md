# 0130. Keyboard and hotkey layer: one capturing listener, canonical chords, a key context gate, fixed Take ID rows, the number-pad table off by default

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U0-web; decision written in the UI plan §2 ADR-D; G1 (a) and G6 (a) are franky's picks pending Caleb)
- **Related:** UI.md rev 4 §0.6 (keyboard, key layouts, typing-safe alternates, platform gotcha), §2.7 (Take IDs); D-005, D-007, D-009; ADR 0115 (bindings: canonical modifier order, `KeyboardEvent.code` names, Ctrl+Space / Ctrl+Shift+Space fixed); `settings/document.rs` `ACTIONS`

## Context

UI.md §0.6 fixes the keyboard: remappable transport keys (Space TAKE, Shift+Space TAKE &
ADVANCE, → NEXT STEP, Esc OUT, Shift+Esc CLEAR ALL, ↑/↓ select, Ctrl+Enter send pending),
fixed Take ID entry keys (0–9 and the numpad digits, Enter, ⌫), typing-safe alternates that
work inside a field (Ctrl+Space, Ctrl+Shift+Space), an optional XPression-style number pad
(open question, G1), and the rule that transport keys are live only in Playout with no dialog
open and no field focused. The settings store already validates chords in one form (ADR 0115).
The UI needs one place that turns a `KeyboardEvent` into one of those meanings.

## Decision

1. **One listener.** `web/ui/lib/hotkeys.ts` installs one capturing `keydown` listener on
   `window` (`install()`), ignores auto-repeat, resolves the key and `preventDefault`s only
   what it resolved, then stops propagation. Full-page views also honor `defaultPrevented`
   so one Esc cannot both leave a field/cancel a modal and close the underlying page.
2. **Chords.** `chordOf(event)` = modifiers in ADR 0115's canonical order `Ctrl+Shift+Alt+Meta`
   plus `KeyboardEvent.code` (`Ctrl+Shift+Space`, `ArrowRight`, `Digit1`, `NumpadEnter`); a
   bare modifier press is `null`. Meta is never read as Ctrl: the settings say what they say.
3. **Resolution order** (`resolve(chord, context, {bindings, layout, takeIdKeys})`): the fixed
   Take ID rows (unmodified digits → `digit`, Enter → `enter`, Backspace → `backspace`), the
   settings `bindings` (action → chords), the alternates (`ALTERNATES`), the number-pad table
   when `layout === 'numpad'`, then the show's Take ID keys (`takeIdKeys[]`, a chord →
   cue / cue-and-take by Take ID). Take ID entry itself (digits, Enter cues, Space with digits
   pending is ignored, Esc clears, unknown → red) is a pure state machine in U1's
   `playout/transport/takeid-entry.ts`; this layer only names the keys.
4. **The context gate** (`KeyContext {screen, dialogOpen, fieldFocused}`): with a dialog open
   only Esc resolves (`dialogClose`); with a field focused Enter → `fieldCommit` (blur, then
   `focusRundown()`), Esc → `fieldBlur` (never OUT), the alternates fire. Common-ui item 15
   additionally admits the send-pending binding (default Ctrl+Enter) while typing in Playout;
   dialogs block it. Esc leaves a focused field first, otherwise cancels the modal, otherwise
   closes the page. Off
   the Playout screen nothing fires (Edit fires only with Settings → Hotkeys → Advanced
   "Enable hotkeys in Edit mode", M5). The transport bar shows "Hotkeys paused while typing"
   while a field has focus (U1).
5. **G1 (a):** `NUMPAD_LAYOUT` = `NumpadAdd` TAKE, `NumpadMultiply` TAKE & ADVANCE,
   `NumpadDecimal` NEXT STEP, `NumpadSubtract` OUT, built as drawn in UI.md §0.6, one constant,
   active only with `hotkeys.layout === 'numpad'` (off by default). Swapping Caleb's eventual
   mapping is one edit.
6. **G6 (a):** Ctrl+Space stays the TAKE alternate; Settings → Hotkeys warns by
   `navigator.platform` (the macOS and Linux notes of m4-wording §2) and offers the Test box
   that shows the resolved chord of the last key (U3); `isReserved(chord)` names what the
   [Change] capture refuses (the fixed rows and the alternates).

## Consequences and verification

- A key does one thing everywhere, decided in one function; the rundown, the data panel and
  the dialogs do not compete for Space or Esc.
- `web/ui/lib/hotkeys.test.ts`: the chord table (every default, both alternates, digits and
  numpad digits, Enter/NumpadEnter/Backspace, a modified digit is not entry, unknown keys),
  remapped bindings, Take ID keys after bindings, the number pad off then on, the context
  gate (field, dialog, other screens, Edit with the advanced switch), reserved chords, display
  names, and `install()` (capturing, once, auto-repeat ignored, default prevented only when
  resolved).

## U1 implementation addendum (2026-12-07; still proposed)

- U1's Take ID entry is a pure table-tested machine. The mounted screen waits for both
  successful cue acknowledgement and authoritative selection before showing “cued”; a
  missing number, including a show shortcut, never issues an HTTP request.
- Custom modals/popups register an optional closer with `holdModal`; consumed Escape
  reaches the top custom modal through `closeTopModal` only when no queued dialog exists.
  A restore offer registers without an effective closer and must still be answered.
- The shell notifies inline editors through `lib/field-keys.ts` before its consumed
  Enter/Escape blurs the field. This lets Enter save and Escape cancel without adding
  another transport listener or relying on a bubbled event that no longer arrives.
- Rundown duplicate/undo/redo shortcuts are screen-scoped editing commands, not
  transport bindings. The mounted rundown handles only unconsumed edit chords on the
  window so a Take-ID-only operator need not click into the list first; fields, modals,
  repeat events and shell-consumed chords are excluded.
- Mounted screen tests exercise the actual shell resolver/dispatcher: one Esc leaves a
  modal field, the next closes the modal, no Esc also OUTs; Ctrl+Enter reaches U2's
  pending-data hook while typing and is blocked by a modal. Custom modal tests cover
  focus acquisition/trapping/restoration and modified Enter never submitting.

## UI-fix amendment (2026-12-07, D2/D3)

Inline action/note forms are not modals: only a key whose target is inside that form is
local. Enter/Escape/Ctrl+Enter stay local; the first Escape leaves a text field and the
next cancels the form. Focus elsewhere always resolves normally. Ctrl+Space and
Ctrl+Shift+Space pass through even inside the form and mean TAKE and NEXT STEP,
respectively (UI.md §0.6 / D-007; round-3 D2 corrected on 2026-12-07 after re-review).
TAKE & ADVANCE remains Shift+Space with no typing alternate.
Only text-entry inputs, textarea, select and contenteditable pause keys. Checkbox,
radio, range, button, file and color controls do not; resolved Space prevents their
native default. Real-workspace regressions live in `lib/ui-fix-keys.mount.test.ts`.

## Held keys amendment (2026-12-07, pre-merge review t_5862947a R1)

A held key is one physical press. Real Chromium and WebKit showed that "ignores
auto-repeat" in §1 was not enough: the layer returned on `event.repeat` without cancelling
the browser default, so a held Space or Enter with a button focused also pressed that button
natively (TAKE then CLEAR ALL; a cue then CLEAR ALL), and the Tab layer's Shift+Enter
(ADR 0135, `lib/tab-order.ts`) clicked the focused button again on every repeat.

1. **Repeats of a key this layer owns are consumed, never fired.** For an auto-repeat
   keydown, `install()` resolves the chord in the current context exactly as for the first
   press; when it resolves (a transport key, a Take ID entry key, a field's Enter/Escape, an
   alternate, a dialog's Esc) the repeat is `preventDefault`ed and stopped, and `onKey` is not
   called. A repeat that does not resolve (typing, held Backspace or arrows in a field, keys
   inside an inline form, a modal's own Enter/Tab) is left to the browser, so field editing
   and dialogs keep their native repeat.
2. **Shift+Enter presses the focused button once per physical press.** The repeat is
   `preventDefault`ed and does not click. Two separate presses still press twice.
3. **Verification in real engines.** `web/browser-tests/held-keys.mjs` (`npm run
   test:browser`) loads the production `hotkeys.ts` and `tab-order.ts`, installs them as
   App.svelte does, and drives Playwright's real key down → auto-repeat → key up in Chromium
   and WebKit with focused TAKE and CLEAR ALL buttons, a text field and a modal button: one
   transport action and no native button press for held Space/Enter, exactly one press for
   held Shift+Enter, field typing/Backspace repeat unchanged, Ctrl+Space once in a field, a
   modal's Enter untouched. Against the previous modules 12 of 26 cases fail; all pass with
   this amendment. CI runs it on the Linux lane. This adds one dev dependency, `playwright`
   1.64.0 (Apache-2.0, exact pin in `web/package.json`), test-only: nothing ships in the app.
   happy-dom cannot replace it because it runs no native keyboard defaults.

## Alternatives considered

- Per-component `onkeydown`: rejected (focus-dependent, untestable globally).
- A global-shortcut plugin: rejected (not pinned; OS-level shortcuts would fire with the
  window unfocused).
- Reading Meta as Ctrl on macOS: rejected (the chords in the settings file must mean the same
  on every platform; Cmd-bindings are a user choice through [Change]).
