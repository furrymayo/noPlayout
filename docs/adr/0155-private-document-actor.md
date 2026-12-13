# 0155. Private document actor and atomic editor records

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package E)
- **Related:** ADRs 0143, 0146, 0150; PLAN §7 M5 tasks 1 and 10

## Context

A New or Duplicate must survive a restart without pretending to be a playable publication.
HTTP cancellation must not cancel a disk transaction after its owner accepted it. The editor
must not introduce blocking filesystem/schema work on the channel action executor.

## Decision

1. `editor::EditorHandle` is a cloneable bounded mailbox (eight pending commands), with one
   dedicated blocking owner. The engine integrator opens it once per engine data directory
   and shares it between both existing HTTP routers. A dropped response does not cancel a
   command. Queue saturation refuses work instead of growing an unbounded command backlog.
2. Each portable id maps to `designed/<SHA256(id)>/document.json`. Hashing the id avoids host
   path semantics in otherwise portable manifest identities. This refines ADR0143's illustrative
   `<graphic-id>` directory spelling, not its wire contract. The record contains version,
   authoring resource, optional publication and tombstone. Revision zero has no publication;
   a future saved record must identify its same revision/id and immutable package hash.
3. Writes use the existing atomic filesystem implementation. The parent directory is synced
   before committing a new child record. Before replacement, preserve a synced last-good
   record. A post-rename directory-sync error is committed-with-warning, NEVER an in-memory
   rollback; callers get `committed` and `currentRevision`. Pre-rename errors keep the prior
   record. A deleted private draft is a tombstone, preventing accidental identity resurrection.
4. Only ids/row metadata are accumulated, not every full document. Read size is checked before
   allocation and after read; individual documents use A0 validation. Admission is bounded to
   4096 identities including tombstones. Unknown storage versions/corrupt records fail closed
   without rewriting source bytes. Automatic last-good recovery is not implemented in this
   slice. A leftover uncommitted directory without current/backup is not a document.
5. The route factory registers list/create/get/duplicate/delete and their OpenAPI operations
   together, with quoted-decimal If-Match and ETag. Whole bodies are drained before handlers,
   bounded independently from the older one-MiB playout cap. Parsing runs off HTTP workers.
   Errors reuse ApiProblem and include safe machine kinds; new words are pending Usopp.
   Frozen contract types stay unchanged; OpenAPI currently uses object bodies with contract
   names in descriptions, not a second handwritten model.
6. This slice does NOT publish packages, implement Save or rename, or advertise
   preview/export routes. Engine startup's single-handle wiring landed with ADR 0157 (the
   handle is `ApiState::editor`, opened under `<data>/editor`; an unopenable store disables the
   editor routes and never stops playout). Saved deletion fails closed until actor-owned
   rundown/on-air usage checks exist. Publication preparation/commit and next-TAKE integration
   remain TODO(M5-E), not a private draft masquerading as successful Save.

## Verification and rollback

Real-filesystem actor and TCP route tests cover private persistence, duplicate identity,
concurrent writers, dropped replies, tombstones, body caps, strict inputs, ETag/If-Match and
OpenAPI registration. Fault-injected filesystem tests cover write/fsync/rename/read-only and
post-commit power loss. These are not CEF or on-air publication tests.

No library bytes, show, active instance, host authority, capability, auth policy, timing or
recovery threshold changes. Rollback: remove the additive route/module integration; leave
private authoring records intact. No migration of existing storage is performed.

## Alternatives considered

Mutable library folders would change air. New/duplicate publishing empty graphics would make
unsaved work playable. An unbounded async queue would retain many four-MiB documents. These
are rejected. A shared cross-process document writer is not implemented or promised.
