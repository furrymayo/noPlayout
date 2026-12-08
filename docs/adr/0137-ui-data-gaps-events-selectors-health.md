# 0137. UI data gaps: Take ID conflict facts, layer selector, show event payload, renumber preview, storage and settings status, Health recovery / remote / events fields

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U0-engine; ui-plan §1.9 is the contract, common-ui.md the overrides)
- **Related:** ADR 0117 (§5 amended for G7), 0118, 0122, 0123, 0124 §5, 0125, 0127; UI.md rev 4 §2.2, §2.5, §2.9, §4, §4.1, §6; D-054 (G7 approved); ui-plan §1.9 GAP-E1…E9, GAP-H1…H7

## Context

The UI round builds against the engine's wire shapes. ui-plan §1.9 listed what the M4 engine
(E, D1, D2, R on `m4/integrate-1`) still lacked for UI.md rev 4: conflict options that did not
cross `PlayoutError`, no layer selector for the strip's [■], a `show` event that forced a
document refetch per keystroke, no renumber preview, the G7 wrap, storage paths, settings
outcomes by field, and the Health recovery / remote / events data. This ADR records how each
was filled and where the shape differs from the plan.

## Decision

1. **Take ID conflict facts (GAP-E1).** `PlayoutError` gains `extra: Map<String, Value>`
   (flattened on the wire, never paths or tokens). `From<ShowError>` fills a `TakeIdTaken` with
   `{number, holderItemId, holderName, nextFree?, options[]}`; `ApiProblem` keeps the map beside
   `kind`. The rundown's ID field offers "Use 16 (next free)" (`setTakeId` with `nextFree`) and
   "Swap with Scorebug" (`swapTakeIds {a, b: holderItemId}`) from these fields.
2. **Layer selector (GAP-E2).** `Selector::Layer {channel, layer}` for `out` and `next-step`
   acts on whatever is on that layer (a rundown item's instance or an "API: …" one) without
   touching the selection; an empty layer is the existing 409 "Nothing is on air on Channel n ·
   Layer l."; TAKE refuses it with 422 "Choose an item to take, not a layer."
3. **Show event payload (GAP-E3).** The `show` event is the `Change` plus `items` (the affected
   items' full content), `order` (every item id in rundown order) **and** `groups` when the order
   changed, items were inserted or removed, or a group changed, `takeIdKeys` when the keys
   changed, and `show {id, name}` always. The snapshot is unchanged; `GET /rundown` stays the
   resync path. One builder, `Actor::show_event_payload`, serves every emitter.
4. **Renumber preview (GAP-E4).** `POST /api/v1/rundown/renumber/preview` with the `Renumber`
   body answers `{assignments: [{itemId, from, to}], range: {from, to} | null, message: "New
   Take IDs: 10–15" | null}` from `numbering::plan` without mutating; a collision is the same
   409 as the edit (shape 1). It is in the OpenAPI document and the completeness list.
5. **G7 wrap (GAP-E5).** `show::model::Allocator::next_free` is the one place the ceiling
   wraps: past 9999 under either rule a new number is the lowest free one; `TakeIdsExhausted`
   only when all 9999 are used (ADR 0117 §5 amended).
6. **Remap message (GAP-E6).** `rundown_edit` adds `message` = `Change::paste_remap_message()`
   to a paste, import or duplicate that remapped; other edits carry none.
7. **Storage facts (GAP-E7).** `GET /api/v1/settings` `status.paths {data, shows, library,
   logs, backups}` from `paths::storage_paths`; as they are for a loopback peer (Settings →
   Storage shows the folder by design), and `paths: null` for every non-loopback peer,
   including data directories outside home. The rest of the status keeps its existing text
   redaction. The OpenAPI response makes paths nullable. `ShowSummary` gains `modifiedUtcMs` (the show
   file's write time through a new `SettingsFs::modified`; `null` when the file system does not
   say). No separate `/api/v1/storage` route.
8. **Settings outcomes (GAP-E9).** Every settings 503 carries `outcome`: `stepFailed` (UI.md
   §4.1 row 1), `pendingWriteFailed` (row 2), `saveFailedUndone` (row 3), `degraded` (row 8),
   and `saveNotConfirmed` for the refusal of a new apply while the last one's directory sync is
   unconfirmed (row 4's warning). `status.runningNow: [{resource, asSaved, note?}]` lists the
   saved channels in slot order, running channels the document no longer has, "Remote control"
   and "RossTalk", computed from the actual running set at every publish; notes are "with no
   NDI output", "not running", "with the previous settings", "on port N", "not in the saved
   settings", "set by the test harness for this run".
9. **Health (GAP-H1…H7)**, all read from existing supervisor / host-bus / gate state, nothing
   on the frame path:
   - `channels[].recovery` adds `restoring` (a cold restore in progress), `restarts` (warm
     promotions + cold restores), `failovers` (warm), `lastFailover {atUtcMs, durationMs?,
     kind: warm|cold, reason}`, `lastRecovered {atUtcMs}`, `cantDraw`, `tries`; `instances[]`
     add `copyOnAir` / `copyInStandby {fidelity: live|checkpointExact|replayed|replayedTimed,
     rebuiltAtUtcMs?, timers[] {label, kind: clock|timer, behindMs?, replayAgeMs?, declared}}`
     and `quarantined {actionId, atUtcMs}`; `standby.inexact[] {instanceId, timers[]}`.
   - `channels[].output.lastRestart {atUtcMs, reason}` after a K5/K6 recycle (kept across the
     respawn's health reset).
   - `health.remote {eventClients, httpRequestsPerMin, lastCommand {atUtcMs, text}}`: the gate
     counts every gated request (60 s window, capped) and records a state-changing request from
     another computer as "METHOD /path" (never a query string); the events handler counts its
     sockets.
   - `channels[].renderer.memoryMb` (and standby, output): resident memory through the pinned
     `sysinfo` (`system` feature only), sampled at most once a second on the blocking pool.
     The supervisor only queues work and polls a ready result; OS enumeration/initialization
     never runs on or delays its failure-detection loop. At most one sample is in flight.
   - `health.events[]`: the last 50 `{atUtcMs, tone: ok|warn|error, text}`, oldest first:
     renderer restarts and recoveries, output recycles, settings applied / rejected / not fully
     applied, a public port held by another program, unknown Take IDs.

10. **Events contract v2 (common-ui item 14).** Every `/ws/events` frame has `epoch`, a
    process-wide 128-bit random hex identifier independent of the persistent token; Health
    carries the same epoch. It changes across engine starts, so clients reset revision floors
    and slices on a new epoch and reject old-epoch HTTP responses. SHA-256 truncation of fresh
    UUIDv7 randomness with `NoContext` (no monotonic counter) supplies the identifier without
    a new dependency.
    `Actor::sync_layers` compares the complete channel snapshot slice after bus updates and
    actor messages and emits `channels {channels}` with a fresh playout revision whenever it
    differs. This covers Result commits, OUT/CLEAR disposal, cue/uncue, show-open cleanup,
    direct OGraf operations, restore and channel add/remove, including changes that leave
    tally unchanged. The payload uses the snapshot's existing channel-ID-keyed object.
    When a socket has sent no frame for 5 s, it sends `heartbeat` with that socket's own
    last-sent revision (no actor round-trip), epoch and `{}` payload, never a revision ahead
    of its queued frames. A heartbeat never advances a client's `since` or revision floor.
    Incoming traffic does not reset this deadline. Upgrade 503 means
    starting; HTTP Health remains a 200 diagnostic and is not the readiness probe.
    `ListenerStatus.suggestedPort` is explicitly named in the schema to match serde;
    the committed OpenAPI fixture is regenerated by `openapi_snapshot_matches_the_committed_fixture`.
    That test guards freshness/routes, not TypeScript field compatibility; a live serde/schema
    test separately proves the listener fields. Token rotation is registered in the document.

## Contract changes (against ui-plan §1.9)

- Item 14 says "array" for `channels`, but the current snapshot and consuming UI contract use
  an object keyed by channel ID. This implementation preserves the existing snapshot shape
  exactly in both snapshots and channel frames; an array migration needs coordinated UI work.

- `RenumberPreview.assignments` elements are objects `{itemId, from, to}` and `range` is
  `{from, to}`, not tuples (the plan left the element shape open).
- The `show` event sends `order` and `groups` together, and also when items were inserted or
  removed (the plan said "when `orderChanged` or a group op"); a client needs the order to place
  an insert.
- Settings `outcome` has a fifth value, `saveNotConfirmed`, for E's existing refusal that the
  plan's four did not cover.
- `recovery.instances[].checkpoint {discardedAtUtcMs?, overdueMs?}` is **absent**: the host bus
  keeps no checkpoint-discard or overdue state to read (`TODO(M6)`, STATUS). The field will be
  added when that state exists.
- `channels[].renderer.paintMs {avg, budget}` is **absent**: `Pong` carries no paint timing
  (`TODO(M6)`); memory ships alone, as the brief allowed.
- `ChildHealth` keeps its snake_case fields; the two new ones are renamed on the wire to the
  plan's `memoryMb` and `lastRestart`.

## Consequences

- The rundown applies edits from the event without a refetch (600 KB per keystroke at 300 items
  avoided); Companion and the kit see the same `Change` as before plus the new fields.
- `sysinfo` 0.40.4 uses the existing workspace pin (`system` feature in the engine, `network`
  in the app). `cargo deny check` is expected to report the line's pre-existing serde_json
  RUSTSEC-2026-0649/0650 advisories; that dependency fix belongs to main, not this package.
- Tests: `playout::error`, `http::problem`, `show::model`, `tests/show_edits.rs` (G7),
  `http/api_tests/routes.rs` (409 body, preview, remap message, OUT/NEXT STEP by layer on an
  OGraf instance), `playout/tests/edits.rs` (event payload), `settings/*_tests.rs` (outcomes,
  runningNow, paths), `playout/files.rs` (`modifiedUtcMs`), `health.rs` (ring, remote
  counters, sampler), `channels_preview_tests.rs` (the fake-renderer rig: warm then cold
  failover, copies, memory, the recycle, the ring).

## Alternatives considered

- A separate `GET /api/v1/storage`: one more route for five strings the settings status already
  travels with; rejected.
- Resending the whole document on every `show` event: simple, 600 KB per keystroke at 300
  items; rejected (the plan's risk list).
- Counting remote requests in each handler: the gate already sees every user-route request;
  rejected.

## UI-fix amendment (2026-12-07, D7/D16)

- Every on-air entry has `takeSeq: u64`, a process-wide monotonic order assigned by the
  playout actor after accepting TAKE/direct-load dispatches. Restore assigns new sequences
  in each channel's journal order using the event live operation stamps: first PlayAction
  for a rundown origin (load_seq fallback for older load-only records), load_seq for a direct
  OGraf load even when it is played later. Cue-time preload order therefore cannot change
  the default OUT or NEXT STEP target after a crash. Retakes get a new sequence; step/results preserve it; disposing an
  instance removes it without resetting the counter. Snapshot and `channels` frames carry
  the same value under the existing epoch/revision rules. The live OpenAPI playout response
  and generated TypeScript wire fixture expose the field.
- OUT/NEXT STEP use the selected on-air item if present, otherwise the highest `takeSeq`
  still on air on the currently displayed channel. No per-window arrival stamps or
  last-local-TAKE override remain. Selection on another on-air channel stays explicit.
- Every degraded settings step carries `channelId: string | null` (GAP-E9). Add/remove,
  reconfigure and restart steps retain that identity through failed apply/undo, reapply and
  status export. Non-channel resources use null. Lights and channel-tab badges use this
  structural field, never human message parsing. Older stored records default it to null.
- Regression tests: `take_sequence_is_process_wide_and_survives_snapshot_channels_step_and_out`,
  the cold-restore test, `degraded_channel_id_survives_failed_apply_and_status_export`,
  `ui-fix-take-seq.test.ts`, the mounted remote-take transport test and `ui-fix-lights.test.ts`.
