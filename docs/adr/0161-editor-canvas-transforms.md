# 0161. Canvas coordinates, hit testing and snapping over renderer frames

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package U1)
- **Related:** PLAN §7 M5 tasks 3/6; D-010; ADRs 0143, 0144, 0145

## Context

The Tauri webview is not the graphics renderer. Its job is selection/gesture overlays over CEF
frames, never a second implementation of text, masks, images or clocks.

## Decision

Compose 2D rotation/translation matrices in parent order. Normalized anchors rotate within local
bounds; Group bounds do not scale descendants. Invert the same matrices for hit testing and
parent-local pointer deltas. Reparenting preserves all world corners and rejects cycles/locks.
Sibling paint order determines frontmost selection; parent masks and inherited eye/lock filter hits.

Fit scales the full document raster uniformly; 50% and 100% retain native proportions and scroll.
Action/title safe overlays use 5%/10% insets; a 10-raster-pixel grid snaps within 6 display pixels.
These spacing/acquisition choices are proposed implementation details, not approved new UI words.
Reference overlay opacity is fixed at 0.5 and never becomes a runtime element or exported asset.

## Verification and limits

Geometry tests exercise roundtrips, rotated reparenting, z-order, eye/lock and raster-unit snapping.
Mounted tests forbid substitute graphic canvas/SVG text. Without the integrated evaluator,
handles are unavailable rather than guessed. A local test-only evaluator stub proves the
offline/frame-position composition without pretending it is R's runtime or a CEF picture.

D4 supersedes the earlier wire-geometry request: MonitorFrame is unchanged. Use the SAME pure
`evaluateTransforms` export that R's Designed runtime bundles, never a second evaluator.
CEF/NDI pixel parity and M2 usability are not established by overlay tests.

## Resume verification

Before D4, static-handle eligibility checked geometric tracks/bindings on the element and its
ancestor chain, including Update transitions and masks. Unrelated elements and opacity-only
tracks did not suppress otherwise valid handles. D4 replaces that Canvas gate with the shared
evaluated projection below; it does not guess where a dynamic element was painted.
`geometry-eligibility.test.ts` preserves coverage of that original static eligibility helper.

## D4 shared evaluator composition

The round-2 proposed helper signature (superseded by D9 below) was
`evaluateTransforms(document, data, segmentId, timeMs): Record<string, Transform & {mask?: Mask}>`.
Entries are parent-local transforms for EVERY element. Group entries additionally carry the
evaluated mask (required for a dynamically bound/tracked mask); static masks may use their
document value. U1 derives world matrices with its existing parent/anchor math. No world matrix
or per-frame payload is required from R. R must verify the helper against evaluate()'s DOM
projection, including prior segments, bindings, parent transforms and mask tracks.

Sample the displayed frame's exact segmentId/timeMs with current draft data; without a frame,
sample the explicit UI scrub point or selected-segment entry. The shell supplies draft data and
a local Timeline `onScrubPoint` callback carrying documentId, documentRevision, editSequence,
segmentId and timeMs. It changes only UI state and refuses stale/out-of-range positions.
U2 must call this callback even with preview off; ordinary accepted preview seeks also update it.

Validate complete, finite transforms and dynamic masks before using the projection for corners,
hit tests, parent clipping and drag/resize bases. Missing/invalid results draw no guessed handles.
Gestures apply only local deltas back to current authoring values, preserving unrelated edits,
bindings, tracks and original defaults; they do not serialize the projected document. A changed
sample/data/target/parent pose or inherited hide/lock cancels the gesture. This does not invent
auto-keyframing or implicit unbinding of a bound/animated property.

`evaluated-canvas.test.ts` and `scrub-point.test.ts` cover the offline/displayed-point selection,
evaluated hit/drag bounds, invalid projection refusal and stale UI-position validation. The
production module was discovered only when R was integrated; the only working stand-in
before that was injected by tests. No interpolation logic is duplicated in U1.

## D9 integrated canonical geometry

R is now integrated. Import its actual evaluateTransforms directly; the U1 type is
`typeof evaluateTransforms`, not a structural stand-in. Its entries are ElementTransforms
with `local` and `world`. U1 maps `local`, applying the same nonnegative size and clamped
opacity as the DOM projection; finite evaluated anchors may extend beyond authored bounds.
The only R helper change adds optional `mask?: Mask` to ElementTransforms, populated for
groups from that same frame.properties[id].mask. No existing field/arithmetic/runtime path
is changed. World geometry remains R's existing output and is checked against U1 corners.

group-mask-parity.test.ts checks mask bindings/tracks/carried entry against evaluate() and
the actual DesignedSurface DOM clipping. evaluated-canvas.test.ts now covers real helper
shape, offline handles and clamping parity as well as its retained negative cases. The old
no-picture handle absence assertion becomes a positive real-evaluator offline assertion;
the prohibition on substitute canvas/SVG text remains. CEF/NDI evidence remains separate.

## Alternatives considered

Rendering the graphic in WebKit, guessing the animation state from wall time or ignoring parent
rotation creates mismatched pixels/handles. Rejected. Rollback: revert additive U1 commits.
