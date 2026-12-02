# 0079. Warm standby stays eligible during a long, progressing action

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** franky (proposed; card t_aa810f85, the first M2 change after the M1 merge). Within PLAN
  §2.13.3a as written and Caleb's D-015; no new Caleb decision is needed unless the reviewer disagrees.
- **Related:** ADR 0052 (fidelity and eligibility), ADR 0062 (host-bus commit rules), ADR 0065, ADR 0067 +
  D-030 (K3b at the end of the 1 s window), ADR 0068 (the 500 ms apply grace, `settled_seq`), the D1
  diagnosis of rework D (t_58a39409, side finding), PLAN §2.13.1, §2.13.3a, §2.14.
- **Code read for this ADR:** main at b0d4055 (M1 merged as 9fbfdca, tag m1): `recovery::eligibility`,
  `hostbus/state.rs` (`settled_seq`, `note_dispatch`, `promote`, `unanswered`, `lose`, `arm`, `expire`,
  `commit`, `page`/`Beat`, `pages`/`PageView`), `hostbus/mod.rs` (`ChannelView`, `Inspect`),
  `supervisor.rs` (`check`, `k3b_step`, `fail`, `standby_eligibility`), `web/host/runtime.ts` (`drain`,
  `dispatch`, `complete`, `bounded`, `snapshot`, `startBeats`). Every name the draft cited exists
  unchanged in that code; the draft was written against PR #2's head, which is what main holds.

## Context

`eligibility()` requires `max(synced_seq, last_applied_seq) ≥ settled_seq`, where `settled_seq` is the
newest seq dispatched at least `STANDBY_APPLY_GRACE` (500 ms) ago (ADR 0068). The page's
`lastAppliedSeq` advances only when the graphic's method promise resolves (`HostRuntime.complete`), and
OGraf graphics resolve `playAction`/`stopAction` at the end of the animation. So for any intro or outro
longer than 500 ms the standby is Not ready from 500 ms after the dispatch until the animation ends.
Basketball package intros are 800–1,400 ms (matchup and stat card ≈ 1,400, scorebug 1,100, ticker 900,
sponsor bug 800), outros 500–800; the weather example's Lottie segment is about 2 s. A K1/K2/K2g/K4
failure in that span goes cold (≈ 330 ms on the M2 mini) instead of warm (≈ 20–30 ms), and the standby
indicator reads "rebuilding / not ready" during every long take. The arm64 records in CI run 46315978062
show it: K2g, standby beating at 27–205 ms, Not ready only because `applied = last − 1`.

PLAN §2.13.3a's Not-ready list is "rebuilding, not yet Synced, not beating, diverged and not yet rebuilt,
or absent". "Has not finished an animation" is not on it; the 500 ms rule was an engineering proxy for
"behind", added so that a standby still replaying or starved would not be promoted. It is the wrong proxy
for a standby that is running the same animation as the active.

Already today a standby is promoted with actions in flight: anything dispatched in the last 500 ms.
Promotion handles that (`ChannelState::promote`): the new active's held results commit, its unanswered
pending seqs get fresh deadlines (`DEADLINE_ACTION` 7 s, `DEADLINE_LOAD` 12 s), and its later live result
commits normally. Only seqs it saw as replay (`seq ≤ replay_upto`) are lost as 504. Nothing in the
commit path depends on the 500 ms figure.

## What makes a standby safe to promote mid-action

A standby copy is the same state as the active when it has accepted the same journal prefix, live
(§2.14, ADR 0062). Completing an action is not a state input; it is the graphic reporting that its
animation ended. Two replicas that started the same `playAction` on the same state, at the same `ts`,
end in the same state. So mid-action promotion is safe when all four hold (in addition to every existing
condition: control healthy, Synced, not diverged, a recovery record per instance, beat fresh < 500 ms):

1. **Caught up.** The standby has *accepted* (handed to its runtime, in order, not as replay) every seq
   up to `settled_seq`. A page that is replaying a snapshot or holding out-of-order actions has not.
2. **Alive.** It beats (< 500 ms, unchanged). A beat is sent from the page's main thread, so a standby
   whose main thread is blocked by the action cannot be eligible. This is what keeps a poison action out
   (see K3b below).
3. **No slower than the active.** Every seq the standby still has outstanding and that is older than the
   grace is still in flight on the channel: either the authoritative page has not answered it, or it
   committed less than `STANDBY_APPLY_GRACE` ago. A standby still running an action the active finished
   more than 500 ms ago is behind (starved, or its graphic diverged), and is Not ready, as today.
4. **Bounded.** Implied by 3 and needs no new constant: the page runtime resolves every method by 5 s
   (load 10 s, `bounded`) and the engine commits 504 for an unanswered seq at its deadline (7 s / 12 s).
   After that the seq has committed, so 3 requires the standby to have applied it within 500 ms.

Fidelity is unchanged: the copy records (live / checkpointed / replayed / replayed-timed) and
exposed-timer flags do not depend on whether an animation is running, so Exact vs Ready-inexact is
decided exactly as now.

## How the outstanding action completes on the promoted page

No new mechanism. The promoted standby is already running the animation, in parallel with the old
active since dispatch. `promote()` arms a fresh deadline for each unanswered seq; when the animation ends
the page's live result commits (`page()` → `commit`), with its `currentStep`. Frames on air continue
from the standby's copy of the animation; the offset between the two replicas is dispatch jitter (ms),
the same as for an action promoted inside today's 500 ms grace. Seqs the standby saw only as replay
still lose as 504 (unchanged; condition 1 means there are none older than the grace). The hostbus unit
test `promotion_mid_action_commits_the_promoted_pages_live_result` holds this to the code: a standby
promoted with a `playAction` unanswered commits that page's later 200 with its `currentStep`, and no
504 is made for it.

## Decision

**Page (`web/host/runtime.ts`).** The beat gains two fields:
- `acceptedSeq`: the runtime's contiguous accepted seq; while replaying a snapshot it reports
  `lastAppliedSeq` instead.
- `outstanding`: the seqs in `(lastAppliedSeq, acceptedSeq]` not yet completed, ascending, at most 16. If
  there are more, the page omits both fields (the engine then falls back to today's rule).

**Engine (hostbus).** `HostUp::Beat` accepts both fields with `serde(default)` (an older page means
today's rule; a beat carrying only one of the two is treated as carrying neither). `PageView` exposes
them (`acceptedSeq`, `outstanding`). `ChannelState` records commit times for the last
`STANDBY_APPLY_GRACE` (`note_commit`, pruned by age like the dispatch times in `note_dispatch`), and
`ChannelView` gains `in_flight`: the pending seqs with no authoritative result, plus seqs committed
within the grace. A seq's commit time is when `commit()` records its result (the API caller's answer),
whether the result came from the page or was synthesised (504), not when the seq-ordered state update
behind it lands.

**Policy (`recovery::eligibility`).** The seq test becomes: `max(synced, applied) ≥ settled_seq`, **or**
(`accepted ≥ settled_seq` and every `outstanding` seq ≤ `settled_seq` is in `in_flight`). Every other
condition is unchanged. `supervisor::standby_eligibility` passes `in_flight` through; nothing else in the
supervisor changes for this.

## K3a, K3b and D-030

- **K3b is unchanged.** The candidate (oldest unanswered live action the active has not applied), the
  watch, the window measured on the active's silence, and the standby evidence (`before` = applied <
  seq, `stale` = no beat > 500 ms) keep using `lastAppliedSeq` and beat age. No constant moves.
  `fail(K3b)` still never warm-promotes (`promotable(kind, standby)` in the supervisor).
- **A poison action is still K3b.** It blocks the main thread on both replicas, so the standby stops
  beating: condition 2 fails, the standby is never eligible, and at the end of the D-030 window it is
  `before && stale` → K3b, quarantine, cold restore without the action. Same timeline as today (≈ 1.5 s,
  up to ≈ 2.1 s on the first-beat-allowance path; see the correction below).
- **What changes is the outcome of K3a with a beating standby.** D-030 ends a watch in K3a when the
  standby is still beating at the window's end, or when it gets past the action. Today the first goes
  cold, because the standby is still "behind" on the action. With this rule it is a warm promotion onto
  the standby that is running the action. That is the intended case: the active stalled (starved, not
  poisoned) and the standby is healthy.
- **Risk accepted.** A poison action that freezes the standby a little later than the active (e.g. a
  long task near the animation end) could be promoted warm and then stall the new active. That gives a
  K3a on the new active, with a fresh standby (replayed, cold-built) behind it; D-030's watch and the
  loop guard then apply as for any K3a. The alternative, refusing warm promotion during any long
  animation, costs ≈ 300 ms of outage on every real crash in an intro, which is far more common than a
  delayed poison.
- **Watch item 2 of the rework D gate (rule B as an extra K3b guard): not adopted.** Rule B would stop a
  standby that is behind (replaying) or loading from counting as K3b evidence. The page cannot carry
  "reached the action" in a beat: a page that freezes on receipt never beats again, so a beat-based test
  would remove real K3b evidence. An engine-side test ("standby had Synced") would send a real poison
  during a standby rebuild to K3a/cold, which replays the poison. Both K3b paths still need the active
  silent ≥ 1.5 s. Recorded; revisit only with field evidence of a false K3b.

## Corrections recorded here (ADR 0067 is merged; it is not rewritten)

- **K3b's worst case is ≈ 2.1 s of active silence, not 1.5 s.** PLAN §2.13.1's K3b budget ("≤ 1.5 s, the
  500 ms line + the 1 s window") and ADR 0067's Consequences bullet ("quarantined at 1.5 s of silence
  plus up to one 100 ms tick") describe the steady state. K3a's first-beat allowance (2 s from configure
  or the first load, D-028) delays the K3a tick itself when the poison lands early in a page's life; the
  D-030 window then still ends at 1.5 s of silence, so the ruling falls at the K3a tick. CI saw the
  poison fixture ruled at 1,645 and 1,665 ms of silence that way (the 1,665 ms on linux push run
  46334792318), and the allowance bounds it at ≈ 2.1 s (2,000 ms + one 100 ms tick). PLAN §2.13.1 now
  states both figures.
- **`k3b_step`'s "recovered" ruling is "within the beat deadline again".** The watch closes with no
  failure whenever the active is no longer stalled against its *current* beat deadline, which also
  happens when a `load` dispatched mid-watch moves the line to 2 s while the page is still silent. The
  variant is now `K3bStep::Cleared` and the log names the silence and the deadline; behaviour is
  unchanged (the next tick re-evaluates against the 2 s line).

## Consequences

- Warm promotion is available through intros and outros of any length that are progressing; the
  standby indicator no longer drops to "rebuilding / not ready" during long takes.
- Wire: two optional beat fields (backward compatible both ways). Beat payload grows by a few bytes at
  10 Hz.
- Tests (unit): eligibility with an outstanding seq in flight (Exact / Ready-inexact as fidelity says);
  stale beat; outstanding seq committed > 500 ms ago (Not ready) and < 500 ms ago (eligible); accepted <
  settled (Not ready); older page without the fields (today's rule); truncated `outstanding` (today's
  rule); runtime reports during a long action and during replay (vitest); `in_flight` bookkeeping in
  `ChannelState`; promotion mid-action commits the promoted page's live result; K3b still fires for a
  poison action and a beating standby at the end of the window is K3a and promotable.
- Tests (conformance): `recovery/kill-mid-intro-{k2,k1}`: K2 and K1 about 800 ms into the ≈ 1,400 ms
  `bball-matchup` intro → warm path, the `playAction` committed 200 with `currentStep: 0`, the frame
  oracle live afterwards; each run records that the play was still unanswered at the kill
  (`playPendingAtKill`) and that the standby was still before it, and fails otherwise.
  `recovery/k3a-mid-intro`: the active alone stalled (`hang 3000`, a control-socket fault, not a
  journaled action) 800 ms into the `long-intro` fixture's 4 s intro → K3a with the play outstanding
  on both pages, the D-030 watch, the standby beating at the window's end → K3a, warm, onto the
  standby still mid-intro; play 200 at step 0, nothing quarantined. Its detection is ≈ 1.5 s of
  silence by D-030's design, so the conformance case asserts no timing; its S7a kind is judged on
  the mid-action K3a line below. The matchup's intro is too short for
  this case (the standby gets past the action before the window ends; that K3a was warm under the
  old rule too). `recovery/poison-action` unchanged (still K3b).
- S7a: new kind `kill-mid-intro` (×20 like the others), K2 at the matchup intro start + 800 ms on the
  Basketball on-air set. Judged by ADR 0068's rules with two additions specific to this kind: every run
  must take the warm path (a cold restore of ≈ 330 ms would otherwise pass a time line), and its fail
  line is the warm K1 line (500 ms, PLAN §2.13.5), since the kind exists to show the warm path is taken.
  The final state is per the frame oracle and the probe. Selectable with `S7A_KINDS` in
  `m1-timing.command`, run by default. M2-mini reference runs (D-027 gate): 20261130T204303Z and
  20261201T105125Z (`docs/spikes/results/`).
- S7a kinds `kill-mid-intro-k1` and `k3a-mid-intro` (selectable, not default): the first is judged like
  `kill-mid-intro`. `k3a-mid-intro` gets its own line, **2,000 ms** (PLAN §2.13.5 "Warm, K3a mid-action"):
  D-030 rules K3a at ≈ 1.5 s of active silence plus up to one 100 ms tick, so the steady-state 1,000 ms
  K3a line cannot apply; the line is the K3a line plus the 1 s window, which is also D-015 Q1's 2 s warm
  bound. On air this is the cost of the rule: a renderer hang during an outstanding action holds the
  last frame ≈ 1.5 s instead of ≈ 0.5 s (mini, 20/20 warm: outage p50 1,496 / max 1,565 ms).
- Docs in the same PR: PLAN §2.13.3a eligibility paragraph, §2.13.1 K3a/K3b budgets and §2.13.5's
  mid-action K3a column; `docs/spikes/
  S7a-recovery.md`; STATUS.md.

## Rollback

Revert the PR. Older pages already fall back to today's rule, so a partial rollback (engine only) is
also safe.

## Corrections after the merge (2026-12-01)

PR #9 merged this ADR, so the text above is not rewritten; two statements in it are corrected here
(cold review of PR #9, findings S1 and N2). Code read: `supervisor.rs` on main at 17192d6 (`check`,
`k3b_step`, `fail`, `poison`, `promotable`, `LOOP_WINDOW`, `COLD_BACKOFF`).

- **"Risk accepted" (K3a, K3b and D-030): the double-fault timeline is longer than that bullet says.**
  A poison action that freezes the standby a little later than the active goes like this:
  1. The active freezes. The standby still beats at the end of D-030's window, so the watch ends K3a
     and the standby is promoted warm, ≈ 1.5 s into the active's silence.
  2. `fail()` resets the promoted renderer's `since` (`sb.since = Instant::now()`), and `check`'s
     `stalled` needs `BEAT_DEADLINE_LOADING` (2 s) since then: the first-beat allowance applies again.
     When the poison freezes the new active, K3a cannot be ruled on it for ≈ 2 s after the promotion,
     and K4 does not see a JS-thread hang.
  3. The stall is seen ≈ 2 s after the promotion. If the fresh standby's page is on the bus and has
     not applied the action, D-030's watch opens again (up to 1 s more); otherwise it is K3a at once.
     A K3a there repeats the promoted kind inside `LOOP_WINDOW` (10 s), so the loop guard sends it cold
     after its first back-off (`COLD_BACKOFF[0]`, 2 s), without quarantine. A K3b ruling from that
     second watch goes cold at once with the action quarantined (`poison`; K3b is not the kind that
     was promoted, so the loop guard does not hold it back).

  So the output holds the last frame ≈ 1.5 s (D-030's window) + ≈ 2 s (the allowance) + the cold
  restore, plus the 2 s back-off on a K3a ruling and up to 1 s if the second watch opens; under the old
  rule it was ≈ 1.5 s + the cold restore (≈ 0.33 s on the mini). The trade stands: the alternative,
  refusing warm promotion during any long animation, costs ≈ 300 ms of outage on every real crash in
  an intro, which is far more common than a delayed poison.
- **Consequences, `k3a-mid-intro` bullet: the 1.5 s is D-030's, not this rule's.** "On air this is the
  cost of the rule … ≈ 1.5 s instead of ≈ 0.5 s" reads as if this ADR added a second. It did not. Read
  it as: on air this is the cost of D-030's window, which this rule turns into a warm promotion: a
  renderer hang during an outstanding action holds the last frame ≈ 1.5 s (the old rule waited the
  same window out and then went cold) (mini, 20/20 warm: outage p50 1,496 / max 1,565 ms). PLAN
  §2.13.5 already attributes the ≈ 1.5 s to D-030's watch and is unchanged.
