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
   action journal in the existing host-protocol Snapshot. A held removal may take the last
   running channel (ADR 0119 §3): that is a transaction undoing its own first add, after which
   startup falls back to last-good/defaults. The later playout package must refuse
   takes while `is_held()` is true; this adapter does not implement playout commands.
4. Release clears the flag synchronously and queues retirement on the manager's bounded actor
   mailbox. A channel still running keeps its journal. A removed channel loses its retained actor:
   the release first journals a `Dispose` for each of its instances (the cut the held removal
   deferred for undo), so the on-air file no longer lists the removed channel's graphics as live,
   then retires the bus actor. If the mailbox is full, a task awaits room rather than losing
   cleanup; ordinary queued releases are ordered before following manager requests. Cleanup
   checks the current hold/running state again, so it cannot retire a channel already acquired
   by the next transaction.
5. The manager's plain `ChannelOpError.message` passes through unchanged. Diagnostic errors stay
   in tracing; the adapter does not introduce filesystem paths or debug errors into UI copy.
6. Harness detection uses one `channels::HARNESS_ENV_NAMES` list next to the unchanged M2 parser:
   `NOPLAYOUT_CHANNELS`, `NOPLAYOUT_RATE`, `NOPLAYOUT_NDI`, `NOPLAYOUT_NDI_NAME`,
   `NOPLAYOUT_NDI_LAYOUT`, `NOPLAYOUT_NDI_FILL`. Presence, including empty/non-Unicode values,
   selects harness mode, and so does an explicit `--port` on the command line (the kit scripts
   `dev-check-fixtures.sh`, `dev-oracle-run.sh` and `m1-timing.command` set none of the names
   and pass only `--port`). A unit test records every actual delegated parser read and compares
   the complete set with the list. The SIZE parser on PR #13 is deliberately not merged here; its
   reconciliation must extend the list when that parser lands.
7. Ordinary launches open the settings store in the data directory and apply its recovered
   document to `EngineResources` with `ManagerChannelOps`. The public listener is the existing
   rebindable server (ADR 0115). Renderer program URLs and host routes use a separate IPv4
   loopback-only listener: ephemeral port at startup, fixed for the process lifetime. The
   private listener starts before channels so cold registrations work during settings apply;
   a public rebind cannot strand a renderer origin. The machine-readable listening line reports
   the public port only. The holder diagnostic follows successful public-port changes.
8. Harness launches retain the original single loopback listener, CLI `--port` (including 0),
   environment parser and renderer/output launch profile. `SettingsMode::Harness` opens the same
   recovery/persistence actor, but excludes listener/channel steps at startup and Reapply.
   Its document remains the recovered saved document, not a synthetic copy of the environment.
   Any valid PUT changing that document's channels or server section returns 409 before pending
   persistence or resource changes, even with restart confirmation. Unchanged sections can be
   saved normally. Messages: "Channels are set by the test harness for this run." and
   "Remote control is set by the test harness for this run." A startup record says
   `channels from environment (harness mode)`. `--port` is a harness override only, and giving
   it selects harness mode by itself (`harness_mode() || port.is_some()`); ordinary launches
   take the port from settings, including first-run defaults.
9. The merged settings routes are installed on the public listener, under its existing policy;
   harness routes use the original loopback test surface. A one-time settings-handle slot lets
   harness host routes serve before recovery: settings requests return 503 until published,
   never a partially recovered document. Health adds `settings` containing recovery/status
   fields only, not the settings document. `harnessMode` makes the saved/running exception
   explicit. Existing internal launch-token/host authority checks remain unchanged.
10. `DisabledRossTalk` applies/undoes disabled configuration only. Enabled configuration fails
    with "RossTalk is not available in this build", unchanged running state, and normal
    transaction rollback. The real listener remains `TODO(M4-D)`, never a successful no-op.
    These startup decisions follow Rayleigh's engineering ruling on t_613c05f1 (2026-12-06).

## Consequences and verification

- Settings can plan from real running resources and require confirmation from the live on-air
  count without blocking the Tokio runtime.
- Tests cover add/remove/reconfigure/restart snapshots, failed restart plus failed restoration,
  synchronous take/cue/dispose counts, remove/undo with a cold-page Snapshot carrying the graphics
  journal, repeated hold/release and committed-remove cleanup, and the real settings actor with
  EngineResources adding channel 2 and refusing its on-air restart with 428 `restartNeeded`.
- Startup tests exercise harness resource preservation through PUT/Reapply, 409 channel/server
  edits without disk/revision changes, deferred routes, live last-good/rejected status in health,
  and disabled-only RossTalk apply/failure/undo. RED/GREEN evidence is retained on t_613c05f1.
- The ignored real-process settings test starts two channels without harness inputs, verifies
  all six children, rebinds the public listener, waits for the old socket to close, asserts
  unchanged child PIDs and then successfully loads/plays the pattern and receives channel-2
  JPEGs. The inherited real harness smoke also verifies Reapply keeps all environment children.
  Both were run locally; this is functional evidence, not the reference-mini timing gate.

## Alternatives considered

- Runtime re-entry for synchronous reads: rejected; it can deadlock on the runtime executing the
  settings transaction.
- Polling async on-air counts: rejected; the next PUT could miss a take that already completed.
- Dropping a removed channel's journal before commit: rejected; rollback could restore a process
  but not the graphics it had on air.

## Amendment (2026-12-06, package R)

- §10's `DisabledRossTalk` placeholder is replaced by the real listener, `rosstalk::RossTalkListener`
  (ADR 0127 §8). `RossTalkOps::apply` takes the HTTP port's access scope and `Step::RossTalk` carries it.
