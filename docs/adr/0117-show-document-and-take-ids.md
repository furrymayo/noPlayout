# 0117. Show document v1, rundown invariants and Take ID transactions

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_4acb40ce, M4-B; integration t_d0d66944)
- **Related:** PLAN §2.6 / §7 M4 task 2, E-021 / ADR 0021, ADR 0108, ADR 0118, D-005, D-009, D-010, D-031, D-032, D-035, UI.md rev 4 §2.2 / §2.7 / §2.10

## Context

The UI, control API and RossTalk must all observe the same rundown and Take ID rules. A UI-only
uniqueness check would not protect remote callers. M4-B builds the pure in-memory model, not the
persistence, playout actor or control surfaces. D-032 also requires pinned action ids to travel
with each saved item; M4.5's data sources and mappings must survive a first-air round trip.

## Decision

1. **Document v1.** `show::Show` is strict camelCase JSON with required fields `schemaVersion: 1`,
   `id`, `name`, `groups`, `items`, `dataSources`, `takeIdKeys`, `onAir`. Groups contain
   `id, name, collapsed`. Each item contains `id, takeId, name, groupId, graphic {id, versionHash},
   data, target {channelId, layer}, liveUpdate, mappings, pinnedActions`. Keys contain
   `key, takeId, action: cue|cueAndTake`. Show, group, item and graphic ids are UUIDv7; channel ids
   are the slot strings `"1"`–`"4"` (0108). Owned ids (show/groups/items) cannot repeat; graphic
   references may repeat. `versionHash` is required and nonempty; package/version resolution is
   the library service's job. `data` is an object. `pinnedActions` holds unique, nonempty action
   strings, not a hard-coded list of clock actions; manifest resolution belongs to playout.
2. **Opaque boundaries.** `dataSources` and `mappings` are arrays of arbitrary JSON values.
   `onAir` is null or an arbitrary JSON object, written by the playout service. Preserve values
   without interpretation (including unknown nested keys), not original whitespace or key order.
   No on-air/cued runtime state or renderer actions live in this model.
3. **Validation and ownership.** `Show::from_json` rejects unknown fields outside opaque/data
   values with the exact field path; structural validation reports missing fields and bad types,
   UUID syntax, integer widths, key action values and pin element types with paths.
   `Show::validate` collects all semantic errors: schema/id versions, duplicate owned ids and
   Take IDs, item/key numbers outside 1–9999, unknown groups, invalid group ordering, channel ids,
   layers outside 1–998 (999 is reserved), empty graphic versions, duplicate/empty pins and keys.
   Missing Take ID key targets are valid. A duplicate JSON key in a hand-edited file resolves
   last-wins (serde_json) before the unknown-field check; this is accepted and not reported.
   `Rundown::new` validates; the model exposes its document immutably. Every edit stages a private candidate, validates and commits once, or changes
   nothing (document, revision, index, history). There is no unvalidated mutable document escape.
4. **Rundown order.** `items` is rundown order. Items form contiguous blocks in `groups` order,
   followed by one ungrouped tail; empty groups are valid. `Position {group_id, after}` inserts
   below an item in that same destination group; `after: None` appends to that block (ungrouped
   means end of show). Multi-move preserves the selected items' original rundown order, not the
   order of ids supplied by the caller. Moving a group stably moves its block. Deleting a group
   keeps its items and appends them, in order, after the existing ungrouped tail. No item or data
   is implicitly deleted. Every successful operation returns a `Change`, including group/key
   edits that affect no item; monotonically increasing revisions tell the actor to persist or
   publish. An idempotent edit is `Noop` with unchanged revision.
5. **Assignment.** Take IDs are per show, never per channel. `NextFreeAfterAbove` is the default:
   use above + 1 if free and within range; otherwise highest in the show + 1. Thus under 12 gives
   13 if free; if 13 is occupied it does not scan past that occupied number for a gap. The item
   above is the preceding item in global rundown order, including across a group boundary.
   With no above, use highest + 1 (empty show gives 1). `HighestPlusOne` always uses highest + 1.
   Batch adds assign in order, each newly added item becoming the above item. The actor supplies
   the settings value rather than this module owning settings, and the settings document stores
   this same `show::AssignmentRule` (one enum, one home; wire names `nextFreeAfterAbove` /
   `highestPlusOne` unchanged). Exact insert/direct set never remaps or permits a duplicate.
   **Amended 2026-12-06 (M4 UI round, G7; supersedes "refuse overflow even if gaps remain"):**
   when highest + 1 would pass 9999 under either rule, the new item takes the lowest free
   number (`Allocator::next_free`, the one place the ceiling wraps, shared with Duplicate, paste
   remaps and the renumber collision suggestion); `TakeIdsExhausted` is answered only when all
   9999 numbers are used, and then the whole batch is refused atomically as before.
6. **Conflicts and copying.** `TakeIdTaken {number, holder_item_id, holder_name, next_free}`
   produces exactly `10 is already Scorebug.` with `Use 16 (next free)` and
   `Swap with Scorebug` for that example. A next-free suggestion starts at the destination's
   highest + 1, scans upward, then wraps to the lowest free number at the ceiling. If all 9999
   are occupied, no free-number option is offered. Duplicate uses that same next-free policy
   and a fresh UUIDv7, never copies the source number. Paste/import first reserves every incoming
   number that is still free (first occurrence wins within a batch), then assigns conflicts in
   input order by that next-free policy. Reservations cannot be stolen by an earlier remap;
   new ids and the destination group replace source identities/membership. All other item
   content is preserved. Existing destination keys never follow a copied item's remap.
   The change returns remapped pairs in input order and the exact UI toast, e.g.
   `3 pasted items got new Take IDs: 2 → 16, 3 → 17, 10 → 18`. `TakeIdTaken` always names an
   item that is in the show: an exact insert whose batch repeats a number is refused first as
   `Invalid` at `items[i].takeId` (`Duplicate Take ID.`), and content or range errors on added,
   inserted or pasted items use the caller's batch index `items[i]…`, not the position the
   item would have had in the document.
7. **Renumber and swap.** A preview computes all assignments and `New Take IDs: 10–15` without
   mutation. Start/step are 1–9999. Group-only renumber is continuous and must not collide with
   untouched items. Whole-show renumber is continuous or groups spaced by tens/hundreds:
   first group starts at `start`, subsequent group bases advance by 10/100 (relative to start),
   step applies inside each block, and empty groups reserve a block. If a large group spills,
   the following group starts no earlier than the next available aligned block. The ungrouped
   tail is the final block. Any result above 9999 refuses the entire operation and preview.
   Renumber/swap simultaneously map old numbers to new numbers for existing Take ID keys;
   dangling key numbers remain unchanged. Ordinary direct number edits do not rewrite keys.
   Undo restores the full old numbers and bindings (0118).
8. **Lookup and integration.** Rebuild a hash index `takeId → item position` on every committed
   edit/undo/redo; `item_by_take_id` is O(1) expected and `describe_take_id` returns
   `<takeId> <item name>` or None. Renumber planning/application, index rebuild, changed-item
   calculation and stable regroup are O(items + groups + keys), using maps/sets rather than
   per-item scans. The actor wraps `&mut Rundown` and owns persistence, live sends, event mapping,
   error logging, manifest checks and channel-existence checks. `Change.take_id_remap` is a report,
   not an instruction to replay edits or mutate keys again; the document already contains them.
   `Change` item sets compare by item id, never by position: `affected_items` are the items
   present afterwards whose content (any field, including `takeId` and `groupId`) differs from
   before or that were added (`inserted_items` is that added subset in input order),
   `removed_items` are the items present before and absent afterwards, and `order_changed` is
   true when the rundown order of the items present both before and after differs; a top insert
   therefore affects one item, and a move within a group affects none.
9. **Wire shapes.** The model's input and output types are the wire types for `/api/v1`,
   `/ws/events` and Tauri IPC; no DTO layer re-describes them. `Position`, `ItemDraft`,
   `ChangeKind`, `Change`, `RenumberScope` (`"show"` or `{"group": id}`), `GroupNumbering`,
   `Renumber`, `RenumberPreview` and `ValidationError` derive serde in camelCase. `Edit` is one
   object per edit, internally tagged by `op` (camelCase variant name) with camelCase fields,
   e.g. `{"op":"renameItem","itemId":…,"name":"Scorebug"}`; every variant is a struct variant
   except `renumber`, whose `Renumber` fields sit beside the tag. `patchData` omits `value` to
   remove a field and stores a present `value`, even `null` (0118 §3). `ShowError` serializes
   (never deserializes) as `kind` (camelCase variant), the variant's fields, then `message` and
   `options` in the exact UI.md words, so clients never compose error text.

## Consequences

- One engine-side rule implementation covers UI and direct API mutations; failures are atomic.
- Copies retain action pins and opaque future fields. No fixtures, file I/O, tokio, HTTP or
  dependency additions are needed. Persistence/API/renderer wiring remain later M4 packages;
  data-source interpretation remains M4.5 (STATUS.md).
- Explicit destination groups prevent accidental broken block order; callers translate a
  selection to `Position`. Deleting a group moves its items rather than discarding content.
- An allocation at highest 9999 wraps to the lowest free number for adds, duplicates and
  pastes alike (G7 amendment above); a show only refuses a new item when all 9999 numbers are
  in use. The assignment rule the operator chose is not changed by the wrap.

## Alternatives considered

- UI-only rules or mutable document access: bypasses engine uniqueness/validation (0021).
- Sort items by Take ID: destroys the operator's rundown order; gaps and arbitrary order are valid.
- Delete a group's items with the group: unexpectedly destructive; explicit delete remains separate.
- Interpret M4.5 JSON now: violates the first-air scope boundary (D-031).
