# 0153. Engine checkpoint lifecycle: scheduling, settled frontier, two-cut history, structured refusal

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_832ef315, package R)
- **Related:** PLAN §2.13.4, §2.13.6, §4.3; ADRs 0056, 0059, 0144, 0149, 0151, 0152

## Context

ADR 0149 names the gaps in the M5-base host checkpoint path: the engine asked for a cut only
when a test called `request_checkpoint`, accepted any frontier inside the channel's seq range,
kept one cut per instance, and a page reported a failed restore as free-form `PageError` text
that unit tests resent snapshots by hand to work around. This ADR records how the engine side
(`crates/noplayout-core/src/hostbus`) and the page side (`web/host/runtime.ts`, `protocol.ts`)
now implement ADR 0149 §2–§6. ADR 0149 stays the binding target; this ADR is the
implementation record and its limits.

## Decision

1. Scheduling rides the existing 250 ms deadline tick in `Actor::run`
   (`ChannelState::schedule_checkpoints(now)`), after `expire`. No new interval, timer or
   timing-path change. A declared, loaded instance is asked for a cut when `CHECKPOINT_INTERVAL`
   (10 s) has passed since its last request or `CHECKPOINT_ACTIONS` (100) have been journaled
   since its last cut. One request is outstanding at a time: the page retries at its own
   quiescent boundary (ADR 0149 §2), and the engine re-asks at the next interval rather than
   on every tick. A request unanswered for `CHECKPOINT_OVERDUE` (30 s) is warned once per
   outstanding request. Requests go only to the authoritative page and never hold, delay or
   reorder a live action.
2. The interval runs from the last request, the action count from the last cut. A cut only
   follows a request, so a cut is asked for at most 10 s after the previous one; measuring from
   the request keeps the scheduler independent of the wall clock a result arrives on and
   deterministic under an injected `Instant`.
3. A `CheckpointResult` is recorded only when (a) it comes from the authoritative page,
   (b) the instance is declared `recovery: checkpoint`, matches the generation and has not
   failed to load, (c) the frontier is that instance's load seq or one of its own journaled
   actions (a seq borrowed from another layer is refused), (d) every lower action of that
   instance has a settled result or is quarantined, (e) `cutTs` is not before the instance's
   `loadTs` and not more than 5 s ahead of engine time, and (f) the serialized state is at most
   `CHECKPOINT_STATE_MAX_BYTES` (256 KiB). The frontier action's own completion is attested by
   the page: on its ordered socket the result precedes the cut, which is why pre-M5 tests that
   elide results keep passing; the engine-side settled check guards the real hazard from ADR
   0149 ("a cut at max-resolved seq while a lower call is pending").
4. History is the newest cut plus `older_checkpoints` (newest first), `CHECKPOINT_HISTORY = 2`
   in total. The on-air log keeps every `Checkpoint` record; `onair::read` rebuilds the same
   two-cut history on restart with original `loadTs` and action timestamps. Checkpoint state is
   bounded per cut and by history length; the action journal head is never compacted by it.
5. The page reports a failed restore as `HostUp::CheckpointRefused { instanceId, generation,
   frontierSeq, reasonCode }` with `reasonCode` in `invalid_frontier | restore_refused`. It is
   sent ahead of the pre-existing diagnostic `PageError` text, which is kept for logging and
   compatibility and is never parsed as an instruction. The page stays unsynced until the engine
   resends.
6. Each connection records which cut its last snapshot carried per `(instance, generation)`
   (`Conn.fed`) and which cuts it has refused (`Conn.refused`). A refusal is honoured only when it
   names exactly the fed cut; a forged, stale or repeated report, or one from a page that was fed
   no cut (the live authoritative page), changes nothing and is logged. An honoured refusal is
   counted once in `Counters.checkpoint_discarded` (Health view `checkpointDiscarded`), excludes
   that cut for THAT page only, and resends the same snapshot cut (`replay_upto`) with the next
   older stored checkpoint, then with none (the timed load-frontier replay). Stored records,
   other pages and the live instance are untouched; the live tail after the snapshot cut keeps
   flowing. Retry is finite: at most `CHECKPOINT_HISTORY` refusals per target restore before the
   load frontier, after which a failed load-frontier replay is a real `snapshot_restore_failed`
   divergence, not a fidelity downgrade.

## Verification and limits

Unit tests in `crates/noplayout-core/src/hostbus/tests.rs` (`checkpoint_frontier_must_be_a_
settled_action_of_that_instance`, `refused_checkpoint_falls_back_to_the_older_cut_then_the_
load_frontier_for_that_page_only`, `checkpoints_are_requested_every_ten_seconds_or_hundred_
actions_and_coalesced`, `checkpoint_history_survives_an_engine_restart_with_the_older_cut`) and
the wire-shape fixture in `wire.rs` cover §2–§6 at the state-machine level; page tests in
`web/host/designed/host-metadata.test.ts` cover the structured refusal and the unsynced wait.
Existing hostbus and HostRuntime tests are unchanged and pass.

Not covered here: the overdue warning is exercised only as a log line; the checkpoint-probe
fixture and deterministic held/deferred A/B/C sequences (ADR 0149 §8), the real-CEF observation
harness (§7, reserved for ADR 0154), M2/NDI kill→rebuild evidence and the editor three-role
matrix are not done by this change. No recovery threshold, detector, renderer pump/guard/lead
or authority policy changed.

## Alternatives considered

A dedicated checkpoint interval would add a fourth timer to the actor loop for no gain over
the existing 250 ms tick. Requiring the frontier action itself to be settled engine-side would
have forced edits to frozen M1 tests and adds nothing the ordered socket does not already
guarantee. Validating refusals against the instance's current newest cut instead of the cut
actually fed to that connection would let a page refuse a cut it never received.

## Rollback

Revert the additive hostbus/host change. Older on-air logs load unchanged (the extra
`Checkpoint` records were always written); newer logs load on the previous code with the single
newest cut. No persisted-state migration or deployment operation is required.
