# 0123. Playout engine: ops, cue/selection model, pending changes, custom actions, state and events

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 package D1; decisions written in the package brief)
- **Related:** PLAN §2.7, §2.9.1, §2.9.2 (`/ws/events`), §2.13.2, §2.14, §7 M4 task 3; ADR 0015, 0017, 0039, 0046, 0062, 0092, 0108, 0117, 0118, 0119, 0121 §3, 0122; UI.md rev 4 §2.2, §2.3, §2.5, §2.7, §2.10; D-005, D-007, D-009, D-010, D-032

## Context

PLAN §2.7 names the operations; UI.md rev 4 names what the buttons act on and the words for
every refusal; D-032 adds the Take-ID action route. The host bus owns instance phase and step
(seq-ordered result commit, §2.14) and the show model owns the document. The engine between
them must act without ever waiting on a page inside its loop, must send nothing when it
refuses, and must give E and the UI one state and one event stream.

## Decision

1. **API shape.** See ADR 0122 §1: one actor, `PlayoutHandle`, `PlayoutError {kind, message,
   fields}`. Op outcomes carry the channel, the bus `Dispatched`, the renderer state (`active`,
   or `restarting` when no renderer is active: the op still changed engine state and the
   journal, §2.7, `202` in E) and a `oneshot` for the page's result. Handle requests time out
   after 10 s with kind `Failed` ("noPlayout didn't answer. Try again.").
2. **Channel rules (decision 12).** Before anything is sent: a channel the manager holds
   (`ChannelGate::is_held`, ADR 0121 §3) → kind `Held` "Channel N is being changed. Try again in
   a moment."; a channel not running (`ChannelGate::is_running`, or no bus actor) → `NotFound`
   "Channel N isn't running."; layer 999 → `Invalid` "Layer 999 is reserved for the test
   pattern." (closes R2-12 and the `testpattern.rs` TODO). The channel's configured layer count
   is not checked here (E, which has the specs). `ChannelManager` implements `ChannelGate`.
3. **Cue / selection (decision 6).** Each channel has at most one cued item (the bus cue slot,
   ADR 0015). The engine keeps one `selected` item: the most recent cue across channels.
   `cue(item)` = select + preload: if the channel's slot holds something else (or the same item
   with other data, graphic, target or override) → `Dispose{Cued}` then `Load{layer, url, data,
   cued: true}` with the item's `LoadOrigin`; re-cueing the same item unchanged is a no-op
   (nothing sent). Cueing an item already on air just selects it and preloads a fresh instance.
   The preload's data is remembered; TAKE refreshes it, not every edit.
4. **TAKE (decision 7).** `take(selector)`, selector = `Selected` (default) | `Channel` (that
   channel's cued item) | `Item` | `TakeId`. With a usable preload (same item, graphic and
   layer, not `LoadFailed`): `Update{Cued, data: <item data>, skipAnimation: true}` first when
   the data changed since the preload, then `Play{Cued}` (the bus moves it onto the layer and
   retires the layer's previous instance: a cut replace, ADR 0039). Without one: `Load{cued}`
   then `Play{Cued}`. The selection stays (D-007) unless settings `ui.afterTakeSelectNext`,
   which cues the next item as TAKE & ADVANCE does. The item's pending changes are cleared (its
   current data went with the take). **TAKE & ADVANCE** = TAKE, then cue the next item in
   rundown order (groups are contiguous, so the next group follows at a group's end); none →
   kind `Conflict` "This is the last item." on the advance only, the take still happened.
   **NEXT STEP / OUT** act on the selected item if on air, else the most recently taken item
   still on air (any channel; API instances count); nothing on air → `NotOnAir` "Nothing is on
   air.". NEXT STEP at the last step (`stepCount` from the manifest; never for `-1`; a graphic
   that ended counts as last) → `Conflict` "This is the last step.", nothing sent. OUT = `Stop`,
   then `Dispose` when its result arrives or 5 s later (relay task with a timeout), only if the
   same `(instanceId, generation)` still holds the layer. **CLEAR LAYER** (the selected item's
   layer or an explicit channel + layer; an empty layer → `NotOnAir`) and **CLEAR ALL** (every
   layer of every running channel except 999; preloads stay) = `Stop{skipAnimation: true}` +
   `Dispose` at once (D-007).
5. **Take ID routes (decision 8, D-032 b).** `takeid_cue(n, target?)`: the optional target is
   RossTalk's `CUE takeid:buffer:layer` override: that one cue plays on the given channel and
   layer without editing the item; a re-cue without an override drops it. `takeid_take(n)` =
   cue + take. `takeid_next_step`, `takeid_out`, `takeid_action(n, actionId, payload)` act on
   the item's on-air instance with UI.md §2.10's errors in order: `NotFound` "No item 47 in
   this show" (nothing changes; the Take ID is listed in Health), `NotOnAir` "10 Scorebug isn't
   on air", `Invalid` with the per-field errors. Nothing is sent on any error. Take ID keys
   (`takeIdKeys[]`) resolve through `take_id_key(key)` to the same cue / cue-and-take.
6. **Graphics.** `GraphicSource` resolves a rundown item's `graphic.versionHash` (the library's
   content hash) or a manifest URL to the manifest's name, URL, `stepCount` and
   `customActions`; `LibraryGraphics` is the library-backed source (`Library::version`), cached
   per hash in the actor because a version is immutable. A missing version is `NotFound` "This
   graphic is no longer in the library." (UI.md §2.5). The library index that maps OGraf
   graphic ids to versions is E's (`TODO(M4-E)`); `instance_load`'s `graphic_id` is a content
   hash or manifest URL until then.
7. **Pending changes / live update (decision 9).** `edit_data(item, field, value)` goes through
   `Rundown::edit_data_field` (typing coalesces in the undo journal). For an item on air with
   `liveUpdate` on, the changed keys are merged and sent as one `Update{data: <changed keys>}`
   150 ms after the last edit; with it off they are pending per item (visible in the snapshot);
   `update_now(item)` sends them, `discard_pending(item)` reverts the document fields to the
   on-air values as one undoable `SetData` edit. Any committed change (edit, undo, redo) runs
   the same consequence pass: data changes follow this rule; a change to a cued item's graphic
   or target re-cues it; a removed item loses its preload, pending keys and selection.
8. **Custom actions (decision 10).** `custom_action(target: instance | item | takeId, actionId,
   payload)`: the action must exist in the graphic's manifest (`Invalid` "This graphic has no
   action called X."); a payload schema is compiled once per (version hash, action id) with the
   library's offline resolver (`Library::schema_validator`) and the payload validated with
   `jsonschema` 0.63.2; refusals are `Invalid` "Check the highlighted fields." with one field
   error per JSON path and are not journalled (§2.13.2). Pinned actions (D-032 a) are this op
   on the item's on-air instance.
9. **Undo/redo guard (decision 11).** Before applying, `preview_undo/redo` and `peek_undo/redo`
   (ADR 0118 §1) are checked: a step that would remove an on-air or cued item → `Conflict`
   "Undo would remove 10 Scorebug, which is on air."; one that would change such an item's
   target or graphic → "Undo would change …". Data-only steps follow §7.
10. **OGraf Server API instances (decision 15, PLAN §2.9.1).** `instance_load(channel, layer,
    graphic_id, data)`, `instance_update/play/stop/custom_action(channel, layer, …)`,
    `instance_clear(channel, layer | all)` with the same checks and journalling; such an instance
    is named "API: <graphic name>" on the strip and in the restore offer.
    `graphic_in_use(graphic_id)` is true for any instance or rundown item using it.
11. **State and events (decision 13).** The host bus is the single source of truth for phase
    and step: each channel actor publishes a `LayersView` (per layer and cue slot: instance id,
    generation, graphic URL, phase, step, at-end, journal length, origin) through one `watch`
    map on every committed change, at the point `TrackOnAir` publishes, per page message or
    command, never per frame. The playout actor mirrors it (refreshed after every dispatch,
    because the bus publishes before it answers), maps instance → item from its own record at
    `Load` dispatch, and derives **tally** (per item: on-air occupancies and cued channels, with
    Take ID). Events: one `broadcast` of `PlayoutEvent {rev, kind: Tally | Playout | Show |
    Restore | Autosave, payload}` with a monotonically increasing `rev`;
    `PlayoutHandle::snapshot()` returns the full state at a rev (show info, selection, tally,
    per-channel renderer state, cued entry and on-air strip, pending keys, restore offer,
    autosave). `EventStream` turns a lagged receiver into a snapshot, drops events at or below
    the snapshot's rev, and drains to the tail so the next send does not lag it again: never a
    gap. Lagged receivers get a snapshot, never a gap.

## Round-2 review amendments (2026-12-06, report `review-r2/report-d1-playout.md`)

- **Pending ends with the instance (finding 1).** When an item has no on-air occupancy any
  more, its pending and debounced keys are dropped and a `pending` event with empty keys is
  emitted; `discard_pending` on an item not on air answers `NotOnAir` and applies nothing.
- **Health follows the mirror (finding 3).** The `playout` Health block is republished on
  every `LayersView` change, not only when the tally changes, so journal lengths and the
  50,000-entry warning are current.
- **One preload per item (finding 4).** A cue on another channel (a retarget, a RossTalk
  override) disposes the item's preload on every other channel first.
- **CLEAR ALL attempts every channel (finding 8).** `clear_all` returns `ClearOutcome
  {actions, failed}`; the event is emitted regardless; `Err` only when every channel with
  something to clear failed.
- **Expected occupancy (finding 12).** Every instance op takes `expect: Option<(instanceId,
  generation)>`; a layer held by another instance answers `NotFound` "That graphic instance is
  no longer on air." before anything is sent. Package E passes OGraf's `graphicInstanceId`.
- **Step 0 until the first play commits (finding 14).** A dispatched play marks the instance
  played; NEXT STEP treats an uncommitted step as 0, so a one-step graphic is refused at once.
  An instance never played (API load) has no last step yet.
- **Selection after dispatch (finding 15); pending per instance (finding 16); re-open of the
  open show answers its info even on air (finding 17).**

## Consequences and verification

- Nothing is sent on a refusal: every error test asserts the channel's `last_seq` unchanged.
- Tests (real bus actors, fake page answering results like a graphic, including `addPoints`):
  cue/no-op re-cue/replace, TAKE with preload, with changed data (Update strictly before Play
  in seq order), without preload, re-take, TAKE & ADVANCE across a group end and at the last
  item, NEXT STEP and OUT targets and the last-step refusal, OUT's dispose on result and the
  5 s fallback (paused time), CLEAR LAYER / ALL leaving 999 and preloads, the reserved layer
  for items / overrides / instances, held and stopped channels, a channel with no active
  renderer (`restarting`), every Take ID route and error text, the RossTalk override, Take ID
  keys, live-update debounce with merged keys, pending/update/discard (undoable), TAKE with
  pending data, re-cue on retarget, the undo guard, custom-action refusal not journalled and
  acceptance journalled, monotonic `rev` and lagged → snapshot, and a 10-step smoke across two
  channels on the Basketball fixture through the real library.
- E translates HTTP, RossTalk and Tauri onto these methods and maps kinds to statuses; no
  string matching anywhere above the handle.

## Alternatives considered

- Awaiting page results inside the actor for OUT and TAKE: rejected (concurrency rules; a slow
  graphic would stall every other op).
- Polling `inspect()` for phase and step: rejected; the watch is pushed at the commit point.
- A data-only undo refused like a structural one: rejected; UI.md §2.3 makes live edits normal.
