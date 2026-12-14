# 0162. Edit shell lifecycle and bounded frame presentation

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package U1)
- **Related:** PLAN §7 M5 task 6; ADRs 0145, 0146, 0150, 0160, 0161

## Context

The Edit shell must not issue playout transport, publish gestures, or keep an extra renderer
running after leaving Edit. Display pictures and command responses can arrive after selection,
draft or engine identity changes. U2 and E are separate, not-yet-integrated packages.

## Decision

Use the existing HTTP client with additive frozen editor route descriptors, quoted revisions,
multipart uploads and binary download handling. Existing authentication policy is unchanged.
Editor events reuse the shell connection through a narrow subscriber registration; they never
replace playout slices. U2 panels mount through the frozen editor-ui.ts props when its module is
present. There is no successful production fake service. Missing E routes remain failures.

A visible workspace acquires a private preview lease, renews every two seconds, and requests
stop on hide/pagehide/unmount. A late start is explicitly stopped after its view has left.
Draft loads coalesce for 100 ms and retain only the newest pending document. Save remains an
explicit action, separate from preview. The shell disables playout keyboard transport in Edit
regardless of legacy inEditMode settings; the on-air badge reads engine channel occupancies.

The picture iterator grants one exact text next credit only when its consumer asks for the next
picture. It rejects unsolicited frames instead of queueing them. Validate bounded inline JPEG
and JSON sizes before decoding; gate presentation by lease, source kind, revision, draft hash,
edit sequence, request id, frame sequence, raster and engine generation. Abort detaches callbacks.
Health has a separate editor row and does not print raw failure text.

## Verification and pause limits

preview-client.test.ts covers bounds, identity and credit/abort behavior. workspace.test.ts
covers visibility, renewal, gesture coalescing, late-start cleanup and epoch-crossing replies.
api.test.ts and events.test.ts cover additive client/event seams. health.test.ts covers the
separate metrics row and raw-failure suppression. Shell and mounted-control tests cover routing,
property transactions and no substitute graphic pixels.

This is a compiling checkpoint, paused for D-060, not M5 completion. E/R/U2 integration, complete
command ordering/recovery cases, native minimize behavior, reference rehydration, eye filtering,
evaluated handle geometry and actual CEF/NDI/M2 evidence remain open. Full acceptance and Usopp
visual review are not claimed. See STATUS.md for milestone state; resume details are handed to
the parent outside the repository. No timing/recovery thresholds or renderer behavior changed.

## Resume verification

The resumed shell serializes preview commands, replaces only adjacent pending seek intents, and
bounds pending work to 16 commands. Issuing a new intent invalidates picture eligibility before
its response arrives; obsolete replies cannot re-enable it. Draft changes cancel pending commands.
Hide/show during acquisition releases the old lease before restarting once. Start refusal has an
explicit failure flag and requires user retry, without fabricating a lease identity or retry loop.
Library GET replies cannot replace a newer same-epoch editor event.

`workspace-races.test.ts` adds failing-first coverage for these races. This remains separate from
native process, rendered-pixel and co-load evidence. Capture callbacks require the typed service's
CaptureResult rather than pretending the void panel command callback can return one.

## D2 Save guards and transfer composition

The additive U1 `composition.ts` seam exports
`RegisterSaveGuard = (guard: () => Promise<boolean>) => () => void`. Edit supplies
the same registrar to DataFieldsPane as a prop and as Svelte context under
`noplayout.edit.registerSaveGuard`. U2 owns link-impact inspection and W1–W7 wording;
the workspace does not inspect S1 state or store links in a Designed document.
No frozen shared file is changed. A composed component module may be supplied by
the parent; otherwise the integrated U2 module loads normally, never a production mock.

Both toolbar Save and U2 transfer's Save first run registered guards in registration
order before taking the publication snapshot. U2's guard first flushes valid field
text synchronously, then waits for parent reactivity and inspects it. The workspace
allows that synchronous flush, but cancels on edits during asynchronous inspection
or confirmation; a later guard cannot invalidate an earlier guard's approval.
Only explicit `true` permits continuation. False, an exception, or a changed
selection/epoch/registration also cancels Save and preserves the draft. Unregister is idempotent
and removes exactly its registration. Concurrent Save clicks do not open duplicate
confirms. Save without guards retains the previous immediate request behavior.

Transfer receives current `{ dirty, revision }` for Designed or Coded selections;
Designed dirty also includes U2's `onPendingChange` notification for unflushed text,
plus `onSaveFirst` through the same guarded Save path. `native` remains explicitly
undefined until E's native bridge is approved; no app capability is presumed.
`save-guards.test.ts` and `composition.test.ts` cover this seam with typed transport
and mounted test-only panel probes. Real U2 W6/E inspection and export integration
remain separate acceptance work; no confirm or route is fabricated here.

## D4 approved contract amendment (contract-only)

Add `setPresentation` to Designed draft-identified preview commands and the
`previewPresentation` route. It carries hiddenElementIds and the existing lease,
revision, editSequence, requestId and draftHash; it has no program-channel target.
Clean capture, thumbnails, exported documents and program output must ignore it.
Add separate `referenceUpload` multipart and `referenceDownload` PNG routes under
the contained editor reference store, never the runtime asset namespace.

TS/Rust route declarations and the common snapshot are amended together, with
strict serde identity/extra-field negatives and compile-checked request/response
parity. This commit registers no server handler or native capability. E owns
containment, byte/id limits and route implementation; R owns presentation filtering.
No MonitorFrame geometry field is added: D4 geometry uses R's shared pure evaluator.

## D2 published link-impact adapter

E published POST documents/{id}/link-impact on its branch with body `{draft}` and
machine-only showId/uses/breaks. U1 registers this local client descriptor alongside
editor declarations, using the existing call()/cancellation/generation/error policy;
it is not advertised in the ordinary served-route OpenAPI snapshot before E integration.
It is a read-only inspection POST and is never automatically retried as a mutation.

The shell accepts a typed linkService prop. Otherwise it composes E inspection with
the integrated U2 module's formatLinkImpact export. Normalize/validate machine shapes,
membership and break codes; never recompute S1 compatibility. U2 alone supplies break
sentences. Missing formatter, unavailable endpoint, malformed response or cancellation
is a failed inspection, NOT a successful empty report. A missing variable name uses
the bracketed variableUnavailable key, not an internal variable id or invented copy.

The local adapter types structurally match U2's published fields/links.ts while that
package is absent; parent integration should import those canonical types directly.
Mounted tests use an explicit test-only Fields probe; real W6 dialogs and live E/S1
effects remain combined-branch acceptance work. Native remains undefined.

## D10 canonical integrated composition

Mount U2's real editorPanels entry by default. Import FieldsProps, TimelineProps,
TransferProps and EditorPanels from that entry, and LinkImpactService from fields/links.
U1 composition.ts is the sole RegisterSaveGuard definition that U2 imports. Delete
the local model/link-impact parser/type copies; no structural stand-ins remain.

Pass U1's configured Response transport to U2 createLinkImpactService. An opt-in
rawResponse client mode returns the original stream without JSON reserialization;
the same request headers/status hooks/generation checks apply. Error-hook parsing uses
a bounded clone, preserving the original stream for U2's decoder. Ordinary calls and
auth functions/policy are unchanged. D11 fixtures are explicitly source-derived, not
claimed as captured live server replies; live E replay remains an integration gate.

Register Fields, Timeline and Coded guards, and include each panel's pending state in
the transfer dirty context. Registration order remains unchanged. Canonical nested
panel guards may flush after tick: tag those writes by panel while its guard runs.
Unrelated operator edits, undo/redo, identity changes or unregister cancel publication;
late panel flushes cannot overwrite such edits. A later Timeline flush may not change
the fields already inspected/approved by W6. Unscoped guards retain their original
strict concurrent-change rejection. No frozen guard signature is changed.

The integrated Timeline onScrubPoint drives the existing validated UI cursor without
requiring a preview lease. Tests mount actual panels, exercise pending Fields+Timeline
and Coded Save, real offline geometry, and W6 Cancel/Save anyway through canonical
transport/wording with source-derived bodies. Native capability and live E/CEF proof
are still separate gates. No U2-owned file is edited by U1.

## Round 4 layout and reference integration

Keep the fixed-height top bar outside shrinkable content. Library and Elements have
separate bounded scroll containers; the global transfer instance hosts dialogs only,
leaving import controls in the Library rather than adding an implicit grid row.
FilePicker renders the existing app button style and a wrapping chosen basename;
native file inputs stay hidden. UI.md specifies Choose file but not every font/reference
picker detail, so those controls reuse the app import pattern pending Usopp review.

Use the approved referenceUpload/referenceDownload methods by default when present,
never runtime assets. Image decoding and current-video-frame capture pass through
canvas toBlob('image/png') before a named PNG upload. Downloads remain binary Blobs.
A 404 is an evicted-reference state with an enabled chooser, not a document edit:
preserve its metadata until the operator replaces it. referenceMissing remains a
bracketed wording key pending Usopp's batch. Key the toolbar by document identity
so a late source decode cannot attach to another graphic. No native capability or
renderer timing change; preview-tree references use ADR 0156.

## Alternatives considered

Borrowing a program/standby preview, optimistic publication, unbounded JPEG queues or a separate
authenticated API dialect would weaken the existing boundaries. Rejected. Rollback is to stop
integrating the additive U1 branch commits; no live deployment or data migration occurred.
