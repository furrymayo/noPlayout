# 0118. Bounded rundown undo journal and coalesced data typing

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_4acb40ce, M4-B; integration t_d0d66944)
- **Related:** PLAN §7 M4 task 2, ADR 0117, ADR 0044 (separate on-air action journal), UI.md rev 4 §2.7

## Context

Every rundown mutation needs an inverse, including batch paste, renumber and key edits. Undoing
renumber must restore both the item numbers and the keys that followed them. Data typing should
not require one Ctrl+Z per letter, and editor undo must never replay or roll back an on-air action.

## Decision

1. **Snapshot inverses.** Each non-noop transaction records the validated before/after show
   snapshots plus the transaction's Take ID remap report. Undo restores before; redo restores
   after, including identities, order, groups, data, pins and keys. Snapshot pairs are explicit
   inverses that avoid partial reversal of a multi-item transaction. Undo/redo return `Change`
   with their own increasing revision, changed/inserted ids and reversed/forward remap report;
   they rebuild the lookup index. These reports are metadata, never actions to reapply.
2. **Depth 200.** At most 200 transactions are retained across undo/redo, evicting the oldest
   when a new edit exceeds the limit. This is enough for a sizeable operator editing session
   while bounding retained history count. Snapshot size still scales with show/data size; this
   is not a byte-memory cap. Failed edits and noops do not record history, increment revision,
   or erase redo. A successful new mutation after undo clears redo.
3. **Typing coalesces only through `edit_data_field`.** The actor supplies a monotonic elapsed
   `Duration` for each data-panel field edit. Consecutive committed typing edits on the same
   item and top-level field merge when the gap since the preceding edit is ≤ 500 ms. Keep the
   earliest before snapshot and newest after snapshot. A changed item/field, gap > 500 ms,
   regressed timestamp, ordinary successful mutation, or undo/redo closes that typing group.
   Undo and redo close it even when there is nothing to restore. Ordinary `apply(PatchData)`
   (e.g. API updates) and whole-object replacements never coalesce. A no-op/failed edit does
   not create a transaction or extend the typing timestamp. The 500 ms window groups natural
   bursts of typing without grouping separate field changes. Deletion and explicit JSON null
   remain distinct (`None` removes; `Some(Null)` stores null).
4. **No playout undo.** `onAir` is stripped from stored inverse snapshots. The playout service
   may update that opaque saved-file field through `store_on_air` (a change record, not an edit
   transaction); undo/redo preserve its current value instead of restoring stale air metadata.
   No cue, renderer, host bus, data-source connection or runtime state is stored here, and no
   undo/redo sends anything. The actor decides how a changed document affects live playout.
   ADR 0044's uncapped on-air action log is unrelated and unchanged.

## Consequences

- Every edit variant, including renumber/swap/paste/key edits, is one atomic undo step;
  there is no separate hand-maintained inverse implementation for each variant to drift.
- Snapshot cloning is O(show size) per committed edit and history memory is proportional to
  retained show sizes. This deliberate tradeoff keeps M4's 300-item model simple and testable.
  If measured editing payloads justify compact inverses later, preserve this API and semantics.
- Typing timestamps are deterministic in tests; there is no tokio runtime, background timer,
  wall clock, file persistence or new dependency in the journal. History is in-memory only and
  begins empty when a saved show is loaded.

## Alternatives considered

- Per-operation delta inverses: less snapshot memory, but more reversal paths and higher risk
  of missing a secondary effect (especially following keys, batch remaps and group moves).
- Unlimited edit history: unnecessary unbounded retention; not required by the on-air journal rule.
- Debouncing every API patch: combines unrelated remote requests and hides distinct undo steps.
- Undo saved on-air state with the document: resurrects stale restore data and conflates editor
  intent with already-dispatched broadcast actions.
