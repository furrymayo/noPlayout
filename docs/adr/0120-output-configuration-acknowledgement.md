# 0120. Configure-only OutputConfigured acknowledgement

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_ed1f3146, M4-C0)
- **Related:** PLAN §2.10.1, §2.11, §4.2; ADR 0050, 0054, 0055, 0067, 0082, 0119

## Context

`ChildHandle::send` proves only that a command reached the child-control queue. Settings cannot
commit an output change until sender creation/drop actually finished. K5/K6 respawns also need
the latest accepted configuration, not the initial environment configuration.

## Decision

1. Control protocol version 5 adds `Event::OutputConfigured { config, ok, why }`. `config` echoes
   the full `OutputConfig`, correlating the acknowledgement with the requested change. Both
   sides reject mixed protocol versions through the existing Hello check.
2. The output sends exactly one such event per `ConfigureOutput`, after its NDI configure path
   finishes sender creation/drop. Runtime/sender errors produce `ok=false` and a reason. Monitor
   settings change only if the NDI configure path succeeds. Runtime checks and frame traffic
   never generate this acknowledgement; there is no per-frame protocol change.
3. Old sender threads still held by a background reaper make the configure result negative,
   including an output-off request. The reaper's completion is counted only on the configure
   path. A stopped queue is not proof that the SDK sender has dropped. This adds no pacer work.
4. The supervisor waits up to five seconds, ignoring unrelated echoed configurations and
   continuing to drive its normal recovery detectors while waiting. Success records the config
   for every subsequent K5/K6 respawn and updates the manager's running spec.
5. Each `ConfigureOutput` ends in one of four typed outcomes: acked, nacked with the output's
   reason, timed out, or lost (no process to ask, or it exited/was recycled before answering).
   Decisions are made on the outcome, never on message text. A nack restores and acknowledges
   the old config before returning the apply error. A timeout or loss first closes/recycles the
   uncertain output wire through the existing K6 path, preserving the loop guard and output
   phase. It then verifies the old config on the replacement. A late reply on the retired wire
   cannot satisfy a later request.
6. Restoration is unverified only when the restore request itself times out or the output is
   lost on that path (exit, failed respawn). Then an explicit failed-undo result is returned:
   the manager retires that channel's process resources and stops reporting its old spec as
   running, while retaining the host-bus journal; a future settings transaction must plan from
   the actual running snapshot, not assume rollback worked. Two states are *not* failed undos:
   - A live output that nacks the restore too (no NDI runtime, a name in use) is on its old
     config again with the error on its NDI health. The apply error is returned as restored,
     carrying the original reason; the restore reason goes to tracing only.
   - A reconfigure while the output is in a K5/K6 loop-guard back-off (no process, respawn
     due) is refused up front, before anything is sent, with "the output is restarting; try
     again in a moment" and restored = true. The pending respawn and its old config are untouched.
7. Startup still sends `ConfigureOutput` after Hello without requiring receiver discovery or an
   acknowledgement to add the channel. A missing NDI runtime remains a channel-health problem,
   not an engine crash. Settings reconfiguration has the stricter acknowledgement boundary.

## Consequences

- Renaming/on-off/fill-type changes add only configure-path messages and bounded waits.
- Config echoes suffice with serialized operations; timeout recovery discards the whole old
  wire. A separate request-id field is unnecessary for this actor contract.
- A refused candidate may briefly replace part of a sender set before undo; the manager never
  publishes the candidate as accepted. Failure to recover the previous set is explicit.
- A process in output recovery can be absent temporarily while its accepted spec remains the
  intended respawn config. A failed settings undo is different: it is removed from the running set.
- No renderer, pacer, conversion, submit or frame-selection behavior is changed.

## Alternatives considered

- Inferring success from output health: 1 Hz stats are not correlated to a configure request.
- Acknowledging queue insertion: claims success before SDK sender creation or drop.
- Returning an error after timeout but keeping the old spec unverified: conceals a failed undo.
