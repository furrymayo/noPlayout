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
Mounted tests require no substitute graphic canvas/SVG text and no handles before a picture.

Frozen MonitorFrame contains no evaluated transforms. Base authoring coordinates cannot locate
animated or geometry-bound elements reliably. Such handles are suppressed rather than presented
as correct. This is an OPEN integration blocker, not an approved PLAN deferral: R/E must provide
evaluated geometry through a reviewed contract amendment before full handle acceptance. No
local evaluator fork is added. CEF/NDI pixel parity and M2 usability are not established here.

## Resume verification

Static-handle eligibility checks geometric tracks/bindings on the element and its own ancestor
chain, including Update transitions and mask changes. Unrelated elements and opacity-only tracks
do not suppress otherwise valid handles. Canvas hit testing uses the same eligibility check
before beginning a gesture; it does not guess where a dynamic element was painted.
`geometry-eligibility.test.ts` covers the distinction. Dynamic handles remain blocked on the
reviewed same-paint geometry seam, not silently replaced with approximate authoring coordinates.

## Alternatives considered

Rendering the graphic in WebKit, guessing the animation state from wall time or ignoring parent
rotation creates mismatched pixels/handles. Rejected. Rollback: revert additive U1 commits.
