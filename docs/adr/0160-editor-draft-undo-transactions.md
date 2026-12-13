# 0160. Editor drafts and bounded undo transactions

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package U1)
- **Related:** PLAN §7 M5 tasks 1/3/6; ADRs 0143, 0146, 0150

## Context

Designer gestures must preview without publishing. Parallel U2 panels must share the frozen
editor-ui.ts callback seam, not reach into a Svelte store or invent another document format.

## Decision

DraftHistory owns a cloned authoring document, saved-base revision and monotonically increasing
editSequence. A transaction id coalesces one drag into one undo operation. Undo/redo advance
editSequence rather than restoring old picture identities. History retains at most 100 documents.
Only explicit Save acknowledges a submitted snapshot; edits made during that save remain dirty.

Property controls validate finite/ranged values and binding compatibility before issuing a
replacement document. The server remains the strict schema/semantic authority. Frozen types
are imported, not copied. Scalar List bindings explicitly select an existing default index.
Lock is inherited through parents. Eye/lock only change editor metadata, never runtime elements.

## Verification and limits

model/draft.test.ts exercises coalescing, bounded history, concurrent-save acknowledgement,
resource-backed element creation, property validation, binding compatibility and inherited lock.
No save is performed by a property, tree or canvas callback. Runtime/engine save integration
requires E; these unit tests do not establish publication or pixel correctness.

## Resume edge validation

Clock value/running controls display both A0's dedicated references and ordinary property
bindings. Unbind removes either form; removing a data clock's value binding makes its source
internal, so the draft does not retain a data clock with no input. Synthetic gradient events
cannot bypass inherited editor lock. Font upload requires the explicit confirmation at the
handler as well as at the disabled control. Adding an image first uploads its bytes, declares
the returned asset and adds the element in one undo transaction; no fake asset is created.

The reference picker is unavailable without a separate editor-only resource adapter. It never
falls back to runtime assetUpload. U1 supplies a local upload/download composition seam pending
A0's reviewed routes; reference PNG metadata stays solely under Document.editor. The missing
route is an integration blocker, not an approved feature deferral.

## Alternatives considered

Saving every gesture can mutate publication timing. Serializing whole UI stores would mix
playout authority with editor optimism. Unbounded history is unsafe on the reference 8 GB host.
These alternatives are rejected. Rollback: revert the additive U1 branch commits; no migration.
