# 0174. Resolve linked fields once and share one per-item update gate

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (S1-links brief, card t_3c01c394); Caleb (D-059, D-060, D-061)
- **Backfilled:** no
- **Related:** ADR 0047, 0122, 0123, 0171, 0172, 0173
- **Sources:** engineering `t_fd48b8ce/s1-spec.md` §§0, 4, 5, 7; S1-links build brief `t_3c01c394/brief-links.md` (wins where different); `docs/01-decisions.md` D-059–D-061; approved design `UI.md` rev 5 §§2.11–2.13.

## Context

Show variables outlive the on-air instance. Every item-data send must resolve the same binding definition against the current store and server timestamp; otherwise OUT/TAKE, preview and recovery disagree. Clock display boundaries and score presses must not generate competing update streams. No journal, checkpoint, paint-probe, renderer or output-timing change is authorized.

## Options considered

1. Resolve separately in TAKE, preview and live-send builders: small local changes, but duplicated rules would drift.
2. Let each graphic own its bound clock and score: fails continuity through OUT and engine/renderer recovery.
3. One pure effective-data builder, with actor-owned variables and scheduling: one rule, serialized with edits and TAKE; requires explicit recovery and undo semantics.

## Decision

Choose option 3. `playout/effective.rs::effective_data` overlays the typed data with each resolvable link, using the store's clock value at the caller-supplied server microsecond timestamp and `format::format_value`. Missing variables/properties, non-scalar fields, incompatible pairs, invalid formats and unmatched choices leave the typed value untouched in the builder and produce structured warnings. A refused link never changes an existing on-air instance: every on-air Update omits refused keys, including live variable/clock pushes, typed edits, Update now/unfreeze and recovery re-pushes. Cue, fresh TAKE and stale-preload refresh before Play use the typed fallback because there is no on-air value to keep. Health renders each warning against that instance's `Origin.data`: when its held value equals typed (or is unknown), it says `It shows its typed value, {typed}.`; otherwise `On air it keeps {last}. The next TAKE shows its typed value, {typed}.` Choice values use labels, booleans Yes/No, missing/null `(empty)`, raw field keys are quoted. On-air Health appends warnings after any journal warning with a single space, without a new wire field.

`ResolvedGraphic` caches all top-level `schema.properties` facts once per immutable graphic version. A string enum is Choice, with `gddOptions.labels[value]` or its value as label. String, integer, number and boolean become Text, Integer, Number and Boolean; numeric minimum/maximum are retained. A type array uses its first non-null entry. Objects, arrays and absent types are not linkable. Hidden scalar fields remain linkable. No nested traversal is introduced.

Cue, fresh TAKE, TAKE's stale-preload Update, live sends, Update now and the recovery re-push use this builder with current engine server time. Caller-supplied OGraf `instance_load` data is not item data and is exempt. `Origin.data`/`Cued.data` record the effective data actually dispatched. Cue sameness compares typed data, links, graphic and target, not changing clock samples; TAKE refreshes a stale preload before Play.

Formats and inverses remain the frozen datasource functions from ADR 0171/0173. The clock display uses direction-dependent rounding, never changes the anchor and never changes the show revision on a tick.

### Update scheduling

One per-item 50 ms gate serves variable changes, clock boundaries and typed live edits after their existing 150 ms debounce. A quiet item is eligible immediately; keys arriving inside the interval merge into the scheduled send, never postpone it. At send time, resolve once and send each on-air instance only keys differing from its `Origin.data`. An empty diff sends nothing and does not advance the last-send time. Explicit Update now bypasses the wait and records a successful send too.

Running clock links schedule their next actual display boundary from the anchor: seconds for `mss`/`seconds`, tenths for `seconds-tenths`/`tenths`, and the proper regime plus the countdown 59.9-second switch for `mss-tenths`. The actor folds the earliest boundary into its existing timer; early fires re-arm with a minimum 1 ms delay. Preserve an armed boundary across score requests so repeated requests cannot starve it. No periodic variable events or show saves occur.

Frozen items accumulate pending keys only when the set grows, and have no display timer. A running clock is noted pending once, including when freezing an already running on-air item. Discarding linked pending keys only drops them; it cannot revert a shared variable or alter the on-air copy. Typed keys retain the existing revert behavior. Off-air items receive no updates; the next TAKE resolves current values.

### Item reset

Reset to the graphic's defaults uses the public `resetData` rundown edit (`{op:'resetData', itemId, data}`). It replaces the item's typed data, including linked fallbacks, without writing any variable, link or hidden action. It is one ordinary undoable edit, never coalesced with typing; undo restores the previous typed data exactly. Existing effective-data/live-update/frozen-pending rules apply, so resolvable links still show their variable values and refused links stay omitted on air. `setData` keeps its linked-field typing semantics unchanged.

### Editing and recovery

- Typing a linked key applies `parse_for_variable` then a variable set, retaining run/stop. Check all field caps/parses and variable range rules on a cloned store before committing either typed data or variables. Mixed edits are all-or-nothing. Linked-only typing returns a Noop rundown Change at the current revision; variables emit their normal changes.
- Link/re-link, unlink and hidden-action replacement are undoable rundown edits with one history entry and normal show events. Validate the item, graphic, top-level property, scalar kind, variable, compatibility and format in the brief's order. Unlink writes the current resolved value as typed before removing the link. Hidden actions are presentation only: both action APIs still run them.
- `SetLinkedFields` and `SetHiddenActions` are actor-internal (`serde(skip)`), not generic `/rundown/edits` operations. The frozen dedicated routes remain the validation boundary; raw edit JSON cannot bypass the graphic/field/action checks.
- Effective before/after diffs use the same store and timestamp. Binding changes enter the gate promptly; ordinary typed edits retain their 150 ms debounce. Unlink and variable-delete bake and compare at one timestamp too, so a clock boundary between those operations cannot create a spurious Update. Identical operations are Noop Changes.
- Deleting a variable converts all its links to resolved typed values in one rundown edit, then deletes/persists the variable. The response and deletion event list fields in rundown order then field-key order. Keep resolution out of `store_variables`.
- Undo/redo preserves today's variables. After swapping a snapshot in, drop links to missing variable ids; keep today's typed value for the same item/key when it exists, otherwise keep the snapshot's typed value. Those items are affected, and validation must succeed.
- Duplicate retains links and hidden actions. Paste/Import retain hidden actions and only links whose variable id exists in the destination show; dropped links keep pasted typed values. Cross-show matching by remote name is an S2 candidate, not S1 behavior.
- K-path recovery uses `LayersView.active_incarnation` with `serde(skip)`, populated from the bus's active incarnation, publishing the mirror on promotion. On a different Some incarnation, enqueue every on-air item's linked keys through the gate; frozen items only become pending for differing effective keys. Rely on the existing bus backlog to deliver after a registering page's Snapshot.
- Cold restore queues the same refresh after a successful channel seed for origins whose item exists in the open show. Do not change the journal, checkpoints or paint probe.

## Verification

Pure seeded properties prove each next clock boundary in both directions and display regimes. A source invariant covers playout modules and was proved RED by replacing fresh TAKE's effective data with `item.data.clone()`, then restored to GREEN. Its named exceptions are typed-document mutation, definition comparison and the one effective-data function, never another OGraf data builder.

`fixtures/test-shows/basketball-s1.show.json` preserves the old show's items, graphic references and targets. Its nine variables, links and hidden actions are checked against the shipped scorebug manifest. Real actor/fake-page tests cover OUT/TAKE continuity, pre-registration K-path backlog delivery, cold restore, frozen recovery, stale preview refresh, no-match Health warnings, atomic typing, unlink/delete, history and copy semantics. Real HTTP tests cover prompt score and binding changes, freeze/Update now, every validation refusal, hidden-action execution and encoded top-level field keys. A five-real-second countdown-under-a-minute test adds Home score every 20 ms through HTTP and checks the real bus action timestamps for the shared gate, clock frequency and display accuracy. No journal, checkpoint, paint probe or supervisor recovery rule changed.

The frozen request/response shapes remain unchanged. OpenAPI removes the four 501 responses; item routes now document their implemented error statuses. Wire fixtures sample actual successful link/default-format, explicit-format, unlink, hidden-action and linked-delete operations plus their 422 refusals.

## Consequences and S1 limits

- Item Reset is one undoable `resetData` edit of typed defaults including linked fallbacks; variables, links and hidden actions are untouched. `setData` remains typing, including variable sets for linked keys.
- Refused links hold each existing instance's last dispatched value, not necessarily its item's typed value. Other keys still flow through the unchanged 50 ms gate. OUT then TAKE loads the typed fallback. Cold restore still rebuilds from load data plus the journal; its linked refresh omits refused keys. No journal, checkpoint, K-path, paint-probe or threshold mechanics change.
- Cued preview instances receive no live pushes in S1; TAKE refreshes them.
- Formatted-clock pushes grow the on-air journal. For one item showing a Game clock over two 20-minute halves: roughly `2 × 1200 + 2 × 60 × 9 = 3480` Updates (1 Hz except 10 Hz in each final minute), plus boundary transitions, actions and score edits. That is below the 50,000-entry per-instance warning, not a guarantee for arbitrary long continuous runs or other high-rate variables. Unchanged key filtering/coalescing can reduce it. No compaction or checkpoint behavior changes.
- Timing qualification uses bus-generated action timestamps, not page receipt timestamps. Unit/HTTP gates do not prove CEF painting or NDI picture continuity.
- Integration, independent owner review, Usopp's new-wording check, native Windows execution and real CEF/NDI acceptance remain separate gates. To roll back this unpushed branch, decline its integration; never rewrite shared history or relabel v2 shows as v1.
