# 0149. Complete checkpoint lifecycle and host protocol evidence on real CEF pages

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §2.13.4/6, §2.14, §4.3, §7 M5 task2; ADRs0052,0056,0059,0124,0144,0145,0148

## Context

At the M5 base, page HostRuntime already defers a checkpoint until no pending/unsettled call,
preserves original load/action timestamps and emits a checkpoint_discarded PageError when a
restore fails. Engine state::page only logs PageError, retains one checkpoint and accepts any
frontier in the channel's range. Unit tests manually send replacement snapshots; this is not
an automatic working recovery lifecycle and is not evidence on real Designed CEF pages.

## Decision

1. R owns completion in `web/host` and `core/hostbus`, plus the minimal Health mapping needed
   to report it. Do not touch the renderer pump, guard, begin-frame lead, K1–K7 detection,
   eligibility timing thresholds or existing tolerances. Checkpoint scheduling is work on the
   stated protocol, not a recovery-grace adjustment. E owns the isolated editor process/session;
   R owns its host-page adapter and can test it with a local session fixture until integration.
2. Engine asks the current authoritative program page every10s or100 actions since the prior
   cut/request, per instance. Coalesce requests, retry at a quiescent boundary via existing page
   mechanism, warn overdue after30s, and NEVER hold a live action to obtain a cut. The page's
   state capture happens synchronously before first await. Deferred is observable, not a reason
   to record a partial checkpoint. A timed-out method whose promise is still unsettled does not
   become quiescent merely because the transport returned504.
3. Validate capture source authority/incarnation, instance+generation, declared recovery,
   finite/timestamp envelope, bounded JSON state bytes and the frontier being an actual resolved
   action of THAT instance, not a seq borrowed from another layer. Engine must have a settled
   cut for every earlier dispatched action of that instance at capture request/result handling;
   retain enough action/result history to verify it. A later live action received while capture
   promise returns belongs to the tail; it never invalidates an earlier synchronous cut. Do
   not “validate” by requiring the whole instance still idle when the response arrives.
4. Keep checkpoint history (newest and at least one older valid cut), each with state/frontier/
   cutTs, alongside the full journal. Bound checkpoint STATE storage separately, not the action
   journal; newest2 is the initial in-memory/persisted history policy. Compaction of checkpoint
   records must not delete the uncapped load/action head. Startup reconstructs the same history;
   a new engine run must still use original loadTs and action ts. Unknown state version/fingerprint
   is a failed restore, never a fallback to an untimed replay fidelity.
5. Replace dependence on parsing free-form error text with a structured page recovery-failure
   message in the host wire (`instanceId,generation,frontierSeq,reasonCode`), validated against
   the snapshot actually fed to that connection. Maintain compatibility with current PageError
   logging for diagnostics, not as an unvalidated instruction to delete checkpoints. A mirror
   cannot discard another page's/global checkpoint through a forged report. Count each rejected
   checkpoint once for the target restore attempt in Health `checkpoint_discarded`, log the
   safe identity/reason, and retry that PAGE with older cut then load frontier. Dispose/reload
   between attempts; do not replay a full head over a partially restored graphic.
6. A failed checkpoint attempt is excluded only for that target restore until confirmed invalid;
   never remove the authoritative live instance, clear air or repeatedly resend the same failing
   cut forever. Retry progresses finitely through stored candidates to the load frontier. If
   the Designed load frontier itself fails/differs, report a real failure/divergence and stop
   claiming Exact; do not mislabel it plain replayed to hide the broken declaration. Exactness
   still follows engine-fed paths, not a page assertion. Page remains unsynced until restored
   and buffered live seqs drain exactly once.
7. Complete §4.3 evidence against REAL CEF pages: program, replacement standby rebuild and
   editor session. Capture actual received Action/Snapshot/TimeSync and graphic serverNow
   observations through a test-only observer, with no public debug endpoint or program authority
   bypass. Assert monotonic utcUs/mono.us in seq order, original journal timestamps/loadTs in
   Snapshot, nonzero lag in Health after controlled page delivery throttling, and restoration
   from checkpoint/timed full replay. Simulate a stepped system-wall source only in the test
   TimeSource seam; never set the host machine clock or replace the production monotonic source.
8. Deterministic CEF tests use R's checkpoint-probe: A/B held, request Deferred, release B still
   Deferred, release A yields highest frontier then C tail exactly once; variant C while A held
   yields later frontier and empty tail. Test forged frontier and failing restore automatic
   older→load fallback, not a harness manually editing snapshots. Before-first-checkpoint K1,
   replacement, second K1 after20s, forced cold and supervised K7 all retain clock exactness;
   default-interval variant proves actual checkpointed promotion too. K reuses these and F4's
   independent NDI receiver, including kill→rebuild→wait60s→second kill.
9. Public web-output late join/reconnect remains M3 under D-031. The M5 late-joining CEF page
   and editor session tests do not accidentally ship `/out/*/program|fill|key` or declare web
   coverage passed. Existing §2.14 CEF tests remain unchanged gates; new Designed tests add
   coverage instead of replacing them.

## Verification and limits

A0's package plan contains the rule-by-rule gap audit with existing file/function/test names.
R must retain RED/GREEN evidence for new protocol rules and exercise actual CEF on development
hardware, labelled functional only. M2 Aqua recovery/NDI evidence and D-027 merge replacement
 gate are still mandatory. Health/UI rendering of the editor row is U; E publishes its process
facts. No threshold or existing detector changes are authorized by this ADR.

## Alternatives considered

A page string asking the engine to discard arbitrary checkpoints is not a safe protocol.
Taking a cut at max-resolved seq while a lower call is pending duplicates/loses effects.
Keeping only the latest checkpoint makes the specified older-cut fallback impossible.
A manually resent snapshot is useful unit scaffolding, not proof of automatic recovery.
