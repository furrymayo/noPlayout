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
   with their own increasing revision, changed/inserted/removed ids, order flag and
   reversed/forward remap report; they rebuild the lookup index. These reports are metadata,
   never actions to reapply. `peek_undo` / `peek_redo` return the snapshot the next undo/redo
   would restore and `preview_undo` / `preview_redo` return the exact `Change` it would
   produce (same diff, next revision), all without mutating; the actor uses them to refuse a
   step before applying it, e.g. when `removed_items` names an on-air item.
2. **Depth 200 and a 16 MiB structural budget.** At most 200 transactions are retained across
   undo/redo, evicting the oldest when a new edit exceeds the limit. Snapshots are structurally
   shared: `Show.items` is `Vec<Arc<RundownItem>>` (the JSON shape is unchanged, a plain array),
   so a snapshot clone copies pointers and an edit replaces only the `Arc`s of the items it
   touched (copy-on-write through `Arc::make_mut`); entry N's `before` is entry N−1's `after`.
   Beside `UNDO_DEPTH`, `UNDO_BYTES = 16 × 1024 × 1024` bounds what the undo stack owns: each
   snapshot is charged, once when created, the serialized size of the items whose `Arc` is not
   shared with its predecessor, plus 8 bytes per item and the serialized header (name, groups,
   data sources, keys); the oldest snapshot is charged in full, and when the oldest entry is
   evicted the next one is re-charged in full. A coalesced typing entry is re-charged against
   the group's earliest snapshot. After each commit the oldest entries are evicted while the
   total exceeds the budget; the newest entry is always kept even if it alone is over budget;
   redo entries come from the undo stack and are cleared by the next edit, so they never exceed
   what undo held. `Rundown::history_bytes` reports the total. Measured on a 300-item show with
   realistic data (20 fields × ~45 characters and 5 opaque mapping objects per item, ≈ 595 KB
   serialized, ≈ 2 KB per item): before sharing, 200 edits of any kind cost ≈ 6.5 MB resident
   per entry (≈ 1.3 GB at depth 200). Now 200 single-field edits charge ≈ 7 KB each (1.4 MB
   total, ≈ 3 MB resident) and 200 show renames ≈ 5 KB each (≈ 1 MB resident), both at full
   depth 200. Whole-show renumbers replace every item: under a first 64 MiB budget, 200 of them
   settled at 108 entries, 63 MiB charged and ≈ 354 MB resident, because an in-memory item is
   about 5.6× its JSON size. That is too much beside two channels of CEF renderers on the 8 GB
   reference mini (D-021), so the budget is 16 MiB (franky, F1 review): whole-show renumbers keep
   about 27 entries (≈ 90 MB resident) and ordinary edits are unaffected (full depth 200 at a few
   MB). Charging a calibrated in-memory factor is the next step if the D-021 run needs more. Failed edits and
   noops do not record history, increment revision, or erase redo. A successful new mutation
   after undo clears redo.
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
   undo/redo sends anything. The actor decides how a changed document affects live playout,
   using the previews in §1 before it applies a step; a peeked snapshot carries no `onAir`.
   ADR 0044's uncapped on-air action log is unrelated and unchanged.

## Consequences

- Every edit variant, including renumber/swap/paste/key edits, is one atomic undo step;
  there is no separate hand-maintained inverse implementation for each variant to drift.
- Each committed edit clones the show's pointer vector, copies only the items it touches and
  serializes only those to charge them; history memory is proportional to what edits changed,
  bounded by the byte budget rather than by depth alone. The item is the sharing unit: a
  one-field change still copies that item (≈ 2 KB here). This keeps M4's 300-item model simple
  and testable; if whole-show edits need more, field-level deltas can replace item copies
  without changing this API or semantics.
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
