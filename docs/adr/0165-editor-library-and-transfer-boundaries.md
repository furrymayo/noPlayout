# 0165. Bounded library operations and structured transfer-checklist input guards

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package M5-U2)
- **Related:** PLAN §7 M5 tasks 6–10; IDEA §5.2; UI.md rev 3 §3.3/3.4; ADRs 0060, 0140, 0146, 0147, 0150

## Context

Library/import/export mutations must be server-confirmed, bounded and cancellable. Native
reveal/folder materialization is an approval-gated E boundary, not a reason to pass a
resource id as a host path. D-060 pauses U2 before its library/coded/transfer dialogs exist.
This ADR records only the tested helper checkpoint and the required integration boundary.

## Decision

1. `web/ui/edit/library/operation.ts` has one active operation with an AbortController,
   30-second default deadline and a cancellation race. Even a service that ignores its
   AbortSignal cannot return a usable obsolete result. Superseding an operation cancels its
   predecessor. Timers/listeners retire on completion. Future mounted callers must cancel
   on teardown/identity changes and apply only authoritative successful responses.
2. `web/ui/edit/transfer/model.ts` consumes the frozen structured `Issue` and checklist
   types. Plain report text includes where/reason, optional technical line and schema path;
   no serialization of raw problem objects. The report is capped at 256 issues/128 KiB.
   Future dialogs must make truncation explicit and retain a full report if E can return more;
   these helpers do NOT claim a completed exact import-error-list acceptance.
3. An ordinary export requires every checklist row to pass. A fallback retry is offered only
   when the font row is warning and every other row passes. Neither font fallback nor a
   prepared artifact can bypass a pending/failed manifest, dependency or thumbnail check.
4. Browser-selected folder entries strip exactly one common picker root and reject traversal,
   backslashes, control characters, drive/colon forms and case collisions before reading.
   At most 4096 files/64 MiB total are read sequentially to bound transient allocation.
   The engine must still enforce its own lower caps and validate all bytes/paths/inventory.
   This is a portable body builder, not a folder picker or an import security authority.
5. Thumbnail URL filtering admits contained API/library-relative paths only; no file/script/
   external fetch is silently accepted. U1/E still need to supply usable resource URLs in
   the composed app. Filename sanitization is for a suggested download name only, never
   engine filesystem write authority.
6. No new native bridge, auth policy or dependency is implemented. Existing restricted
   reveal_path cannot take resourceId. E must supply its approved local resolver/materializer
   and U1 must connect it through a reviewed seam before these required actions work.
   Existing playout importer and sibling import follow-up remain untouched.

## Verification and limits

The model suite exercises fail-closed checklist combinations, structured report contents,
portable folder encoding and pre-read path/case controls, cancellation, late completion,
deadline and subsequent-operation recovery. It is unit evidence only.

Library badges/menus/thumbnails/usage note, Coded lock/defaults/segments, exact import dialog,
export checklist/download/native-folder workflow, font import/confirmation and screenshots
are NOT delivered. There is no panel index or U1 parent wiring in this checkpoint. The
unfinished mount-test suite and UI drafts are outside the build, not skipped production tests.
No real endpoint, picker, generated package, CEF/NDI or M2 co-load claim. Resume requires the
remaining package work; nothing in IDEA §5.2 is declared deferred or dropped by this ADR.

## Alternatives considered

An unbounded request or optimistic library mutation can report an operation that never
happened. Arbitrary host paths and invented shell commands extend authority. Treating every
warning as Export anyway can publish a broken package. These are rejected. Rollback is to
stop using the additive helper branch; no publication, live-profile or shell change occurred.
