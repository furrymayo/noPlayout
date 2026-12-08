# 0142. Bounded transport dispatch ordering

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky, card t_d0d66944 (UI fix pass 2, slice B Claude re-review)
- **Related:** ADR 0129 (HTTP client and confirmed edits), ADR 0130 (keyboard), ADR 0140 (data flush)

## Context

The shared transport chain preserved key/click press order through a data flush, but waited
for each complete HTTP answer. A held TAKE could sleep for a retry; a hung TAKE could block
OUT and CLEAR ALL without limit. The review requires bounded client-side ordering; strict
engine ordering via sequence numbers is deferred. Expired unsent TAKEs need a toast.

## Decision

1. Keep one chain for keyboard, rundown, strip and transport clicks. Each started entry
   releases the next on its answer, 25 ms after POST dispatch, or 500 ms after starting,
   whichever comes first. Dispatch is the invocation of fetch, not arrival of response
   headers or body. The 25 ms gap gives loopback and CORS preflight time to land in order;
   it does not guarantee engine arrival order. An engine-side sequence number is the later
   strict fix. The returned promise still resolves on completion for response-dependent callers.
2. TAKE holds the entry through the existing at-most-300 ms data flush. A queued Take ID TAKE
   still requires an OK cue answer. If its 500 ms hold expires first, invalidate that unsent
   TAKE so a late cue answer cannot put it on air after a later CLEAR ALL. Check validity
   again after asynchronous preparation and before dispatch. Expiry clears that queued
   Take ID slot, so a later press reserves a fresh entry with its own bound. An expired,
   unsent TAKE shows `errors.TAKE_NOT_SENT` (provisional wording for Usopp's confirmation).
3. Preserve the generation/show guard for waiting entries. A test reset also invalidates
   old entries and releases their gates; every test suite exercising the chain resets it.
4. Transport and cue routes never automatically retry a held response, even when a caller
   passes retryHeld=true. Show the refusal through the existing error presentation. This
   supersedes ADR 0129's generic held retry for these routes only; unrelated retry policy
   remains outside this slice and is owned by UI fix slice A. Clear the held line when
   transport is enqueued (the press), not again at delayed dispatch; a held answer that
   arrives after an already queued OUT must remain visible whether it beats the 25 ms
   pacing timer or arrives after the OUT. Direct, non-chained API calls still clear on call.
5. Press order owns an already queued TAKE: 12 Enter Space then digits 13 or Backspace still
   sends the TAKE for the successful cue of 12, within the bounded hold. Editing the Take ID
   display retires that display, not a preceding transport press.
6. CLEAR ALL is the emergency exception to press ordering: both keyboard and click paths
   invalidate every unsent entry (including an in-flight data flush), clear the queued Take
   ID slot and submitted cue display. Unsent work drops at once; CLEAR ALL stays behind an
   already-dispatched entry until its answer or at most its 25 ms gap. Already dispatched
   requests are not cancelled. Deliberately superseded TAKEs do not show a timeout toast.
   The show menu's clear-before-open/new uses the same chain and the same preempt mode; it
   still waits for the actual CLEAR ALL answer and preserves its existing error handling.
   Playout retires its pending cue, submitted display and queued TAKE slot synchronously on
   every transport reset, and also when the show id changes; late cue answers cannot revive them.

## Verification

Committed C1–C5 review regressions cover held/hung TAKE with OUT and CLEAR ALL within 50 ms,
failed flush recovery, refused-Add reservation reuse, and queued TAKE before digits/Backspace.
Unit tests distinguish dispatch, answer and the exact 500 ms fallback, retain the full 300 ms
flush ordering, reject old show/generation entries, and isolate reset queues. A late cue answer
after the fallback cannot send a TAKE behind CLEAR ALL. Mutation controls prove guard, display
cancellation, manifest-refresh and reset tests fail without their respective protections.
D1 pins the 700 ms re-press to exactly one TAKE; D2/D5 pin the timeout toast; D3/D4 pin
stacked queue cancellation within 50 ms; D6 pins CLEAR ALL during the 300 ms flush; D7
covers both a late cue and cancellation during its subsequent flush. Removing the post-flush
validity check makes the latter D7 and D5 regressions fail.

## Consequences

A network request already dispatched is not cancelled or interpreted as acknowledged merely
because the chain advances. Engine events remain authoritative for selection and on-air state.
The 500 ms fallback is per started entry, not a global deadline for an arbitrarily long queue.
No dependency, wire contract, auth policy or engine behavior changes. The only added feedback
is the provisional toast when a TAKE expires unsent; intentional emergency cancellation is silent.
