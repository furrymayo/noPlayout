# 0142. Bounded transport dispatch ordering

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-07
- **Deciders:** franky, card t_d0d66944 (UI fix pass 2, slice B Claude re-review)
- **Related:** ADR 0129 (HTTP client and confirmed edits), ADR 0130 (keyboard), ADR 0132 (data flush)

## Context

The shared transport chain preserved key/click press order through a data flush, but waited
for each complete HTTP answer. A held TAKE could sleep for a retry; a hung TAKE could block
OUT and CLEAR ALL without limit. The review requires bounded client-side ordering, not an
additional engine queue or a new UI indicator.

## Decision

1. Keep one chain for keyboard, rundown, strip and transport clicks. Each started entry
   releases the next on its POST dispatch, its completion, or 500 ms, whichever comes first.
   Dispatch is the invocation of fetch, not arrival of response headers or body. The returned
   promise still resolves on completion so response-dependent callers retain their semantics.
2. TAKE holds the entry through the existing at-most-300 ms data flush. A queued Take ID TAKE
   still requires an OK cue answer. If its 500 ms hold expires first, invalidate that unsent
   TAKE so a late cue answer cannot put it on air after a later CLEAR ALL. Check validity
   again after asynchronous preparation and before dispatch.
3. Preserve the generation/show guard for waiting entries. A test reset also invalidates
   old entries and releases their gates; every test suite exercising the chain resets it.
4. Transport and cue routes never automatically retry a held response, even when a caller
   passes retryHeld=true. Show the refusal through the existing error presentation. This
   supersedes ADR 0129's generic held retry for these routes only; unrelated retry policy
   remains outside this slice and is owned by UI fix slice A.
5. Press order owns an already queued TAKE: 12 Enter Space then digits 13 or Backspace still
   sends the TAKE for the successful cue of 12, within the bounded hold. Editing the Take ID
   display retires that display, not a preceding transport press.

## Verification

Committed C1–C5 review regressions cover held/hung TAKE with OUT and CLEAR ALL within 50 ms,
failed flush recovery, refused-Add reservation reuse, and queued TAKE before digits/Backspace.
Unit tests distinguish dispatch, answer and the exact 500 ms fallback, retain the full 300 ms
flush ordering, reject old show/generation entries, and isolate reset queues. A late cue answer
after the fallback cannot send a TAKE behind CLEAR ALL. Mutation controls prove guard, display
cancellation, manifest-refresh and reset tests fail without their respective protections.

## Consequences

A network request already dispatched is not cancelled or interpreted as acknowledged merely
because the chain advances. Engine events remain authoritative for selection and on-air state.
The 500 ms fallback is per started entry, not a global deadline for an arbitrarily long queue.
No dependency, wire contract, auth policy, engine behavior or user-facing indicator changes.
