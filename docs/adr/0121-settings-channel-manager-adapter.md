# 0121. Settings channel operations over the serialized channel manager

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_d0d66944, I1 brief)
- **Related:** PLAN §2.11, ADR 0108, ADRs 0115–0116, ADRs 0119–0120, UI.md §4.1

## Context

The settings transaction interface has synchronous reads and hold/release hooks. The channel
manager is an asynchronous actor. Entering the runtime synchronously from the adapter would
risk deadlocking the settings transaction. A failed operation can also fail its internal undo;
the saved document then differs from the running process set.

## Decision

1. `channels::ManagerChannelOps` implements `settings::ChannelOps`. Its asynchronous constructor
   seeds an adapter-owned `BTreeMap<String, ChannelSpec>` from `ChannelManager::specs()`. The
   settings actor is the only channel-set writer after startup. A successful operation updates
   the mirror; a failed operation re-reads the actual running set before returning the manager's
   unchanged plain error message. A failed restart plus failed restoration therefore cannot
   leave the old channel advertised as running. No `block_on` or `block_in_place` in the adapter.
2. `ChannelManager::onair_watch()` exposes the per-channel counts as a Tokio watch receiver.
   The host-bus actor publishes changes before dispatch/result replies, at the same point that
   observes layer/instance changes, without allocating full journal views. This is not a timer
   poll. Cued instances do not count. Removed/unavailable channels have no count and read as zero.
   Re-enabling a retained channel's count is ordered in its bus actor, so a concurrent take cannot
   be overwritten by a stale inspection. Restart and internal restoration re-enable the count.
3. Hold/release are idempotent by channel id. Holds are shared synchronized flags, immediately
   visible through `ChannelManager::is_held()`. While held, removal stops its children and removes
   output/monitor resources, but does not dispose the graphics or retire the host-bus actor.
   Re-adding the channel reuses the actor, and a cold program page gets its load plus ordered
   action journal in the existing host-protocol Snapshot. The later playout package must refuse
   takes while `is_held()` is true; this adapter does not implement playout commands.
4. Release clears the flag synchronously and queues retirement on the manager's bounded actor
   mailbox. A channel still running keeps its journal. A removed channel loses its retained actor.
   If the mailbox is full, a task awaits room rather than losing cleanup; ordinary queued releases
   are ordered before following manager requests. Cleanup checks the current hold/running state
   again, so it cannot retire a channel already acquired by the next transaction.
5. The manager's plain `ChannelOpError.message` passes through unchanged. Diagnostic errors stay
   in tracing; the adapter does not introduce filesystem paths or debug errors into UI copy.
6. Harness detection uses one `channels::HARNESS_ENV_NAMES` list next to the unchanged M2 parser:
   `NOPLAYOUT_CHANNELS`, `NOPLAYOUT_RATE`, `NOPLAYOUT_NDI`, `NOPLAYOUT_NDI_NAME`,
   `NOPLAYOUT_NDI_LAYOUT`, `NOPLAYOUT_NDI_FILL`. Presence, including empty/non-Unicode values,
   selects harness mode. A unit test records every actual delegated parser read and compares the
   complete set with the list. The SIZE parser on PR #13 is deliberately not merged here; its
   reconciliation must extend the list when that parser lands.

## Consequences and verification

- Settings can plan from real running resources and require confirmation from the live on-air
  count without blocking the Tokio runtime.
- Tests cover add/remove/reconfigure/restart snapshots, failed restart plus failed restoration,
  synchronous take/cue/dispose counts, remove/undo with a cold-page Snapshot carrying the graphics
  journal, repeated hold/release and committed-remove cleanup, and the real settings actor with
  EngineResources adding channel 2 and refusing its on-air restart with 428 `restartNeeded`.
- Engine startup wiring is not complete in this checkpoint. Card t_613c05f1 asks the orchestrator
  to select the stable renderer HTTP origin / rebind policy, including harness server edits.
  It must be resolved before settings-driven startup and its real-process gate are claimed.

## Alternatives considered

- Runtime re-entry for synchronous reads: rejected; it can deadlock on the runtime executing the
  settings transaction.
- Polling async on-air counts: rejected; the next PUT could miss a take that already completed.
- Dropping a removed channel's journal before commit: rejected; rollback could restore a process
  but not the graphics it had on air.
