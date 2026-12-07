# 0132. Schema-generated data forms, local typing echo and custom-action payloads

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (card t_d0d66944, M4 UI package U2; UI plan §2 ADR-F and §3 U2)
- **Related:** ADRs 0117, 0123, 0128, 0129, 0130, 0131; UI.md rev 4 §0.4, §0.6, §0.7, §2.2, §2.5, §2.10; Usopp's M4 wording pass Q1/Q2; D-007, D-032, D-035

## Context

OGraf graphics expose a GDD schema for data and optional schemas for their actions. The
Basketball fixture and the EBU examples need ordinary fields and one-level lists, not a JSON
editor. Item data is not schema-validated by the engine, so the UI must refuse invalid edits.
Action payloads are also validated by the engine and return JSON-pointer field errors.

## Decision

1. `web/ui/playout/data/schema-form/model.ts` is the pure form model: strings (single-line,
   multi-line, colour swatch plus hex, package file/image path, enum/select), integers and
   numbers with raw text kept until valid, booleans, one-level objects and arrays of strings
   or objects. GDD labels precede JSON Schema titles, then humanized keys. Order and hidden
   annotations are respected. Unsupported kinds show Usopp's read-only sentence, never JSON.
   No schema-form dependency is added.
2. Validate type, required, numeric bounds, enum, string length and pattern before sending an
   edited field. Invalid raw numeric input reaches the parent as invalid text so it cancels
   any older queued value, rather than silently sending the last valid number. `Field`,
   `ArrayEditor` and `SchemaForm` share the model; arrays send the whole array as one field.
3. The data panel reads U0's store and route table. Typing is the sole local echo (ADR 0129):
   PATCH one field 100 ms after its last input, only if valid. Reconcile authoritative data
   without tracking the local echo in the effect. Focused remote changes wait until blur;
   unrelated server updates do not erase queued local fields. Cancel unsent timers on
   selection loss/change, engine-generation change or unmount. The engine remains the tally,
   pending and on-air authority; no request result is interpreted as a completed TAKE/OUT.
4. Update/Ctrl+Enter flushes queued valid PATCHes before `itemUpdateNow`; a refused field
   stops that send. Discard cancels unsent local timers before `itemDiscardPending`. The
   shell owns shortcut dispatch; a dialog blocks pending sends. The selected item's title
   states cued/on air/frozen and the pending footer reads the engine's changed-key count.
5. Actions use their manifest names. Cued-only action buttons stay visible but disabled with
   Usopp's single hint line; pin toggles remain usable and are server-confirmed edits.
   Payload forms are shared with the strip, submit only filled keys (false and zero count),
   and map 422 pointers to inline errors. Empty fields are unchanged. Selection changes close
   an inline action form so its payload cannot migrate to another item. The additive
   `inlineDialogKey` helper in the shared keyboard installer recognizes `data-inline-dialog`:
   Enter stays with the payload form, Ctrl+Enter never sends panel data, first Esc leaves a
   field and focuses its dialog, second Esc cancels. The panel has no competing key listener.
   Action-form completion/cancel returns focus through U1's `focusRundown` action.
6. Reset means the manifest's defaults, not values at the last TAKE (Usopp Q1). It sends
   `setData`, confirms only on air with live updates enabled (Cancel default), and uses the
   approved reset/frozen toast. Missing manifests show the missing-graphic state; library
   and import buttons appear only when U1 has registered their shell actions.
7. A shared reactive manifest cache calls `libraryGraphic`. All HTTP work uses U0's client,
   including epoch/generation guards. Data-source links, overrides and controls stay hidden
   until M4.5. User wording is centralized in `wording/data.ts` and `wording/strip.ts`, with
   snapshots for Usopp and explicit WORDING markers where neither spec supplies words.

## Verification and limits

- `model.test.ts`: every supported GDD kind, defaults, depth limit, order, labels, required,
  bounds/enum/length/pattern, invalid numbers, filled-key payloads and JSON pointers.
- `SchemaForm.mount.test.ts`: array add/remove/reorder/edit, object sibling preservation,
  unsupported values never rendered as JSON.
- `DataPanel.test.ts`: mounted title states, missing/no-schema graphics, action/pin state,
  debounce, focused remote guard, invalid-value cancellation, selection/unmount/generation
  cleanup, PATCH-before-Update and Discard, dialog/handled-key pending suppression.
- `OnAirStrip.test.ts` exercises the shared payload form with a fake HTTP client. Fixture
  browser captures use the actual Basketball manifest but are not proof of live engine data,
  Tauri focus behavior or NDI. U1 owns the enclosing Playout grid; integration and human
  built-screen review remain acceptance work.
- The engine's whole JSON Schema vocabulary is not an M4 form requirement. Unsupported
  constructs keep defaults and the read-only note; no raw JSON escape hatch is offered.

## Alternatives considered

A schema-form library would add an unpinned dependency. An optimistic shared document would
let local typing replace engine truth. A reset to last-TAKE values duplicates Discard and
misstates on-air live-update behavior. These alternatives are rejected by the round's plan.

## Amendment — 2026-12-07, UI fix round slice B (D5/D6/D10–D12/D17/D19)

The integrated Playout screen follows selection only when the selected item id or its target
channel changes, not on document replacement. Cue-driven collapsed-group expansion is local
view state; it never creates a show edit, autosave or undo entry. Scrolling follows selection
or the selected row becoming visible, never unrelated channels frames. Fast arrow keys step
from the last requested cue until authoritative selection catches up.

Enter immediately clears submitted digits and shows neutral `cueing N…` (WORDING for Usopp).
TAKE/TAKE & ADVANCE during the cue POST wait for success; failure drops the queued action.
Esc after Enter is OUT. The cued checkmark still requires tally, and missing tally expires
back to empty two seconds after acknowledgement, never back to typing.

Manifest requests release their in-flight identity on every exit. A 404 is cached until the
engine generation or library reload/import changes. Restore GET responses are guarded by
the restore slice revision; a 404/NO_RESTORE_OFFER response dismisses an obsolete prompt.

Regression evidence: `Playout.regression.test.ts` adopts U1 P1/P2/P4/P5/P6/P7/P8/P9 and adds
the shell keyboard table; eleven assertions failed on the integrated base and pass after
these fixes. `manifests.retry.test.ts` adopts W7 P3 (one request before, two after the fix).
The existing group-expansion test now requires visible rows AND zero edits while retaining
its unchanged-document assertion; the old requirement to write an expansion is superseded
by D12, not removed for convenience. No native/NDI acceptance is claimed.

### D8/D9/S8 — data before TAKE and retained typing work

This supersedes decision 3's 100 ms/cancel-on-selection rule: the debounce is 150 ms, matching
UI.md. Every queued field captures its original item, value and engine generation. Blur,
selection loss/change and unmount flush it to that item; only an engine-generation change
may drop it. Late responses cannot update another process or another selected field.

TAKE and TAKE & ADVANCE use `data/flush.ts`'s single visible-panel hook on both keyboard and
click paths. It includes already in-flight PATCHes as well as queued fields, and waits at
most 300 ms. A refusal, local validation error or timeout does not block transport: show
the existing `N changes not sent` wording and keep field errors visible. This is distinct
from Update/Ctrl+Enter, which still stops on a refused field. No confirmation is introduced.

`Playout.data-regression.test.ts` adopts the B-owned U23 P1/P2/P3 probes and controls, adds
blur/unmount, delayed acknowledgement, refused-field, hung-field, generation and seven
no-dialog transport/strip click cases. Ten assertions were red before these fixes. The
older cancellation and exact-debounce tests are retained with the new binding semantics
and stronger item/body assertions; no tests are deleted or skipped. S1/S2 inline hotkey
routing probes remain slice A's ownership; this slice does not change the shared listener.

### D13/D18 and R13–R15/S9 — row identity, defaults and inventory

Each mounted Playout owns its row memo. Unchanged item identity plus row-relevant tally and
on-air facts (tag, step metadata, selection), channel chip and missing-library state keep
the same row object. Full channels/tally replacements with identical facts do not render
all children again. Removed/hidden rows are evicted; the cache cannot grow beyond the
visible rundown. The optional cache leaves standalone `rundownRows` callers pure.

The adopted U1 P10 measurement mounts 300 items, two channels, then applies 100 channels
frames with one alternating on-air step, flushing Svelte synchronously after each frame.
On this happy-dom host before memoization: 1119.3 ms total / 11.19 ms per frame; after:
435.7 ms total / 4.36 ms per frame. The initial integrated-base run (before scroll/cue fixes)
was 1345.5 ms / 13.45 ms per frame. These are wall-time observations, not a native WebKit
latency guarantee. `rows.memo.test.ts` asserts row identity, changed-item replacement and
cache eviction (RED before memoization, GREEN after).

D13 chooses the lowest unused rundown layer in 1..20 on the shown channel, L1 if full;
OGraf provides no default layer. See `wording/playout-fix-inventory.md` for Usopp's note.
R13 moves the keyboard glyph into the table and removes unused words; R14 reconciles U1's
status with integrated routes; R15 cleans up a cancelled file picker on the next pick even
when a webview omits `cancel`. S9 centralizes the unchanged NDI Tools link label. Regression
tests first failed on the missing row identity, L2 default, picker cleanup, stale status and
wording inventory, then passed. No dependency or timing-path changes.

### Slice B re-review — ordered transport and non-disruptive reload

The shared `actions.sendTransport` promise chain owns every Playout transport/cue send:
keys, Take ID entry/shortcuts, rundown clicks, post-add cues, transport buttons and strip
OUT. Its unit of work includes the data flush AND the following TAKE; later actions cannot
overtake a flush. Separate TAKE presses still produce separate sends. During an unanswered
Take ID cue, keyboard and button TAKE/TAKE & ADVANCE instead share one replaceable slot,
reserved on the chain at the first press. Cue failure drops that slot. A later OUT/cue can
retire entry feedback but cannot erase an earlier queued TAKE. Waiting sends are bound to
the engine generation and show; a new process/show starts an independent chain. This is UI
request ordering only, not a change to the engine or renderer timing path.

Library reload/import retires missing/failed/loading manifest entries and all in-flight
request identities, while ready manifests remain rendered. Ready entries refresh in the
background without a loading transition; a refused refresh retains the last ready value.
Only the latest request identity can replace it. Engine-generation changes still invalidate
every entry. The rundown manifest cache refreshes its ready entries too.

An acknowledged arrow cue stops supplying the arrow origin on any later selection change;
if selection moved elsewhere before the answer, the answer retires that origin immediately.
The selected-id/channel following trackers reset with the engine generation. Local group
expansion overrides are removed when their groups disappear or become expanded in the show.
Unanswered Adds reserve their default layer on their channel until the edit succeeds or
fails; process reset clears reservations. With only L1 occupied, two fast Adds choose L2/L3.
The existing all-layers-used fallback remains L1.

Verification: `Playout.regression.test.ts` and `Playout.data-regression.test.ts` adopt Claude's
B1–B11 re-review probes. All seven findings were reproduced RED before their fixes. B3,
B4b, B5 and B6 remain passing controls. B6's original null-tag assertion is corrected:
the still-selected off-air item is PVW, as `rundownRows` has always derived. The prior fast
arrow test now requires only the first cue before its held answer, then both cue ids in
press order afterward; no press is dropped. Additional tests cover mixed click/key wire
order, queued TAKE then OUT, remote selection before cue acknowledgement, exact free-layer
choices, and manifest background refresh/failure/retired-response handling. No dependency,
wording, layout, native acceptance or timing-path change is implied.
