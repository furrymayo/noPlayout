# 0207. A page's live answer counts as liveness for K3a

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-21
- **Deciders:** Caleb (option A, "fix slow-load A", 2026-12-21); franky (which messages count,
  the clock seam, the tests; t_8fbcda89)
- **Related:** PLAN.md §2.13.1; D-028, D-030; ADR 0062 (engine deadline answers), ADR 0067
  (K3b, applied-seq exclusion), ADR 0075 (start-up bound, first-beat allowance), ADR 0079
  (standby progress); diagnosis t_4965614d (`OrgWork/engineering/t_4c67f271/slow-load-control.md`);
  ADR 0189 (cold-replay poison attribution, open on its own branch)

## Context

The supervisor's K3a test (`supervisor.rs` `check`) takes its line from the channel's *current*
phase (2 s while any instance is `Loading`, else 500 ms) but measured the active page's silence
from its *last beat*. A graphic whose `load` keeps the page's main thread busy sends no beat
for the whole load. When the page answers, the engine commits the `Result`, the instance leaves
`Loading` and the line drops to 500 ms at once, but the page's next `Beat` arrives a little
later. A supervisor tick (every 100 ms) inside that gap judged the whole load-time silence
against 500 ms and failed a healthy renderer as K3a.

Any load silent for more than 500 ms and answered inside the 2 s loading line was exposed, with
a probability of about (Result→Beat gap) / 100 ms. The diagnosis (t_4965614d, a Linux x64 host, fake
pages) measured it:

| Arm | Result → next Beat at the engine | Runs | K3a |
|---|---|---|---|
| A: fake page as shipped (Nagle on) | 40 ms in 38/40, 0 ms in 2/40 | 40 | 6 |
| B: `TCP_NODELAY` | 0 ms | 40 | 0 |
| C: `TCP_NODELAY`, page beats one beat period (100 ms) after answering | 100 ms | 20 | 20 |

Every failure was `K3a … for 500ms` with `loading=false` at about 1.75 s of silence; the 2 s line
never fired. Nothing in the protocol requires a beat right after a result, and the real host page
(`web/host/runtime.ts` `startBeats`) beats on its own 100 ms timer, independent of results.

Caleb chose option A: a page's answer counts as a sign of life. Option B (keep the loading line
for silence that began while loading, until the next beat) was not taken.

## Decision

1. **Which messages count as liveness.** The active page's silence restarts at:
   - a `Beat` (as before);
   - a **live `Result` from the authoritative page** (the active renderer's program page): any
     `Result` that is not a replay (neither marked `replay` by the page nor a seq the engine fed
     that connection as replay). That includes an answer the engine drops or only compares
     (a late or repeated answer): the page sent it, so its thread ran;
   - its registration (as before).

   Nothing else counts: not `Synced`, `PageError`, `CheckpointResult`, `CheckpointDeferred` or a
   repeated `Register`; not a replay `Result`; not any `Result` from a page that is not
   authoritative (standby, preview, web mirrors), whose silence therefore feeds K3b's
   "standby stopped" test, standby eligibility (ADR 0079) and the standby health check exactly
   as before; and not the engine's own deadline answer (504, ADR 0062), which commits without
   the page saying anything.
2. **Where.** `ChannelState::page_at` (`hostbus/state.rs`) sets the connection's `beat_at` to the
   receipt instant for a live authoritative `Result`, before it commits. `beat_age_ms`, which K3a,
   K3b and Health (`pages[].sinceLastMs`) read, is therefore "since the page last showed it is
   alive". No new field, no wire change, no web change.
3. **Unchanged:** every threshold and deadline (500 ms beat line, 2 s loading line, K3b's 1 s
   window, D-028's 5 s start-up bound and the first-beat allowance, the 12 s / 7 s action
   deadlines), the back-off and loop guard, the K3b/quarantine rules (ADR 0067, D-030), CI policy
   and the E-040 process boundaries. The K3a decision itself is unchanged and now has names:
   `beat_line` (the line from the current phase) and `k3a_stalled` (silence past the line once the
   first-beat allowance is over).
4. **Clock seam.** `ChannelState::page` delegates to `page_at(conn, msg, now)` and `pages` to
   `pages_at(now)`. Production passes `Instant::now()` exactly as before; tests pass controlled
   instants. Same shape as ADR 0189 §R3's seam on its branch, so the two merge mechanically.

### Why this cannot mask a real hang

- The answer restarts the silence **once**, at the instant it arrives. A page that answers and
  then blocks sends nothing more, so its silence grows from the answer and it is K3a at the first
  tick past the line: 500 ms after the answer when nothing is loading, 2 s while another load on
  the channel still is (`a_page_that_answers_then_hangs_is_k3a_one_line_after_its_answer`).
- A hung page answers nothing. A load that is never answered keeps the channel `Loading` and is
  K3a on the 2 s line timed from the page's last beat, as before; the engine's 504 at the load
  deadline does not restart the silence
  (`a_load_that_is_never_answered_still_hits_the_loading_line`).
- A poison action (ADR 0067, D-030) is by definition never answered by a page stuck on it, so the
  K3a that opens the K3b watch and the "both pages still stopped" ruling see the same silences as
  before. ADR 0067's applied-seq exclusion is about beats (`lastAppliedSeq`) and is untouched. A
  standby's answers never count, so the standby side of every K3b ruling is unchanged.
- ADR 0189 (cold replay, open on its own branch) attributes on replay evidence. Replay answers do
  not count here, so a fresh page frozen in a replayed suspect is judged on the same silence as
  before.

The cost is bounded: compared with before, a page that answers and then hangs is detected at
most one line after its last answer instead of (sometimes) at the tick right after it. That is the
same allowance a page gets after a beat.

## Consequences

- The false K3a on a slow-but-healthy load is gone, whatever the Result→Beat gap (0 to 500 ms
  tested at every millisecond and before/after each message on a controlled clock,
  `a_slow_load_answered_before_its_next_beat_is_never_k3a_at_any_tick`). End to end, Arm C
  widened to a 200 ms gap is the regression test
  (`a_slow_load_whose_next_beat_lags_its_answer_is_not_a_failure`; at Arm C's 100 ms, the tick
  period itself, main still passed 1 run in 20 on a Mac Studio), and the E5 control
  `a_slow_load_is_not_a_failure` ends its load on the engine's clock (held until the host bus
  reports 1.5 s of silence while `Loading`) instead of a 1.7 s page sleep.
- One remaining false-K3a shape is option B's and is not covered: a `Dispose` of a graphic that
  is still loading drops the line to 500 ms while a page that really is busy in that load stays
  silent. That page is genuinely blocked; whether to wait for it is a separate decision.
- Health's `sinceLastMs` for the active page now resets on its live answers as well as its beats.
- Recovery code changed, so D-027's macOS gate (S7a on the M2 mini at the final head) applies
  before merge; that run is a separate ask.
- ADR 0189's branch also changes `supervisor.rs` and `hostbus/state.rs` and adds the same
  `page_at`/`pages_at` seam and a `ReplayStep` page message. Whichever merges second rebases;
  `ReplayStep` must then be classified in
  `only_a_live_answer_from_the_authoritative_page_counts_as_liveness`, whose exhaustive match
  will not compile until it is (this ADR's rule: it does not count).
