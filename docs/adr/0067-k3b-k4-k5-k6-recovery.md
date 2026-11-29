# 0067. K3b poison-action detection, K4 UI-thread probe, K5/K6 output recycling

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** franky (rework B t_820e54ac of PR #2)
- **Related:** PLAN.md §2.13.1, §2.13.3, §4.2, §5.1, §5.4; ADR 0062, 0065, 0066; D-030

## Amendment (2026-11-29, D-030, rework D t_58a39409 of PR #2)

> **Decision 1: K3b is ruled at the end of the 1 s window, not as soon as both pages are
> stale.** Before, the supervisor quarantined at the K3a tick when the standby was already
> silent, or at the first later tick it was. On macos-x64 CI `conformance/weather` that
> quarantined a valid `playAction` three times: the action resolves at the end of a Lottie
> intro, and both pages went silent about 0.6 s during it while the standby was registered,
> caught up to the action and not loading (diagnosis on the card, STATUS C7). "Both stopped
> after the same seq" is true of any two replicas partway through a long action, so a slow
> action and a hung one only differ in whether they come back. Now the active beating again
> inside the window is no failure; the ruling at the end is unchanged (K3b if both are still
> stopped before the action and the standby is silent, else K3a). `K3B_WINDOW`,
> `BEAT_DEADLINE`, `BEAT_DEADLINE_LOADING` and the 1.5 s budget are unchanged. Cost: a real
> poison is quarantined at 1.5 s of silence instead of as early as 0.5 s; the output holds the
> last frame meanwhile. Rejected: the rework D rule B (count the standby only when caught up
> and not loading), which the evidence showed changes none of the three verdicts. Also: any
> `fail` closes an open watch, because the watched action belongs to the failing
> incarnation. Pure ruling in `supervisor::k3b_step`, tick-level tests in `supervisor::tests`
> (slow action not quarantined; real poison K3b at 1.5 s; standby past or beating is K3a).

## Context

PLAN §2.13.1 gives the detector and the action for K3b, K4, K5 and K6. Building them in M1
left these questions open:

1. K3b reads "both stopped after the same last-dispatched `seq`". The bus knows what it
   dispatched, and also each page's `lastAppliedSeq` (ADR 0062). Which one identifies the
   poison action?
2. K4 needs the UI-thread latency in every `Pong`. Today the renderer's main loop answers
   `Ping`, and that loop is the CEF UI thread, so a hung UI thread looks the same as a dead
   process.
3. K5 stuck and K6 both recycle the output process. What carries over to the new process
   (slot phase, timecode epoch, dump directory, an injected fault), and what is the loop
   guard for K6?
4. The output's one-shot `NOPLAYOUT_FAULT_INJECT` only exists in a `fault-inject` build. How
   does conformance run K5 stuck end to end without shipping that feature?

## Decision

1. **K3b = K3a with an unanswered live action that neither page got past, still so at the end
   of the 1 s window** (amended by D-030, see below). At K3a on the active, the supervisor
   takes the oldest live action the authoritative page has not answered
   (`InstanceView.firstUnanswered`, the bus's pending map) and checks that the active's
   `lastAppliedSeq` is below it. If the standby has not applied it either, the supervisor
   watches both pages for 1 s (`K3B_WINDOW`) and rules only when the window ends, i.e. when
   the active page has been silent for its beat deadline + 1 s (1.5 s at the 500 ms line, 3 s
   at the 2 s line during a load). Inside the window, the active beating again ends the watch
   with no failure, and the standby applying past the action is a plain K3a at once
   (warm-promoted). At the end, a standby still before the action and silent for more than
   its 500 ms deadline is K3b; one still beating is K3a. The window is measured on the
   active's silence, not from the tick that saw K3a: when K3a itself is seen late (inside the
   2 s first-beat allowance after a configure, promotion or first load), the ruling can come
   less than 1 s after that tick, but never before the same 1.5 s of silence, and never on
   the K3a tick. The pending map is
   used, not "dispatched past `lastAppliedSeq`", because a page rebuilt by replay does not
   advance `lastAppliedSeq` for replayed entries (ADR 0062). Comparing applied seqs alone
   quarantined an innocent `playAction` after a cold restore under load in the first local
   run. K3b quarantines exactly that action (`ChannelState::quarantine(seq)`) and writes a
   `quarantine` on-air record so a restart keeps it out. Then it always cold-restores: the
   standby holds the same poison, so it is never promoted. The record and `View.quarantined`
   carry PLAN's message, "‘<action>’ froze this graphic and was skipped" (`customAction`'s
   id, else the method). Snapshots already carry `quarantined: true` and the host runtime
   already skips those entries.
2. **The ipc thread answers `Ping`; the UI thread runs a posted probe.** The renderer's
   control-rx thread writes the `Pong` itself, under a write lock shared with the main loop.
   On each `Ping` it posts one probe task to the main loop if none is outstanding. `Pong`
   gains `ui_latency_us`: the larger of the last probe's queue-to-run time and the age of a
   probe still waiting. A hung UI thread therefore reports growing latency while the process
   still answers. K4 fires on no `Pong` for 500 ms **or** `ui_latency_us` > 500 ms.
   `PROTO_VERSION` goes to 3, because postcard is not self-describing. The output reports 0.
   `Down::HangUi { ms }` is the dev fault (`ctl hang-ui <ms>`).
3. **Recycle = kill, wait for exit (≤ 2 s), respawn on the old slot phase.** The supervisor
   now owns the output process. K6 is the child exiting, or no `Pong` for 500 ms. K5 stuck is
   `SenderStuck`. Both call the same recycle:
   - The new process gets `--phase-ns <first epoch>`. Its epoch is the first slot boundary
     of the old timeline at or after its own start, so mode-A renderers' begin-frame
     deadlines stay aligned. `k` and the UTC/timecode origin are new (PLAN §5.1: "a new
     epoch", logged), and the bus slot clock moves to the new epoch.
   - `--generation N` puts a dump into `<dump>/g<N>`, so it never overwrites the dump of the
     process before it.
   - The respawn removes `NOPLAYOUT_FAULT_INJECT` from the environment, so an injected fault
     fires once.
   - After the respawn the output is `Activate`d on the active ring. No renderer is touched.
   - The record has path `output` and the flag "NDI output restarted: a sender stopped
     responding". Its `switchedMs` runs from detection to `Activate`.
   - The §5.4 loop guard covers **both** K5 and K6, because both cost the same process
     restart. A recycle within 60 s of the one before backs off 5 s / 15 s / 30 s. After 3 in
     5 min the channel goes `outputRed`, and recycling continues every 60 s. `outputRed`
     clears after 5 min with no recycle.
4. **Conformance builds a second output binary.** `cargo xtask conformance` also builds
   `noplayout-output --features fault-inject` into `<target>/fault-inject/`, and passes its
   path as `NOPLAYOUT_CONFORMANCE_FAULT_OUTPUT`. `recovery/output-recycle` points one engine
   at it (`NOPLAYOUT_OUTPUT`) with `block-fill@120:3000`. The shipped binaries never carry
   the feature.

## Consequences

- Conformance gains `recovery/poison-action` (new fixture `tests/conformance/fixtures/
  poison-action`) and `recovery/output-recycle` (K6 kill, K5 stuck). `recovery/warm-and-
  loop-guard` gains K4 by UI latency. All are functional. Their timing belongs to S7a/S7b on
  reference hardware.
- K3a with an action outstanding may wait up to 1 s longer before promotion, while the
  supervisor watches both pages. K3a with nothing outstanding is unchanged. This is inside
  K3b's 1.5 s budget, and K3a's warm budget is measured by S7a.
- Since D-030 a poison action is quarantined at 1.5 s of silence (plus up to one 100 ms
  supervisor tick, the same sampling as K3a's 500 ms line), never earlier; before it, as early
  as the K3a tick. The output holds the last frame throughout.
- A mixed install (an old renderer or output with a new engine) is refused at `Hello`
  (proto 3).
- The respawn runs inline in the supervisor loop (no CEF, so it takes milliseconds). A
  respawn that fails retries on the loop-guard back-off.
- TODO(M2): K5 slow/stuck against `NdiSink`, and the receiver reconnect time (S7b).
