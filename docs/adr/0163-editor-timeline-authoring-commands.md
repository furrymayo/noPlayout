# 0163. Editor timeline authoring commands and separate scrub state

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package M5-U2)
- **Related:** PLAN §7 M5 task 5; IDEA §5.2; UI.md rev 3 §3.2; ADRs 0143, 0144, 0146, 0150

## Context

The frozen document model already owns segment ids, property types, keyframe easing and
stepCount. U2 must author these without adding a second evaluator or touching playout.
D-060 pauses M5 at the next green checkpoint while S1 takes priority. This checkpoint is
pure authoring helpers, not working timeline controls or a completed M5 task 5.

## Decision

1. `web/ui/edit/timeline/model.ts` returns replacement documents/tracks without mutating
   its inputs. A caller supplies one `onDocumentChange` transaction through the frozen
   `editor-ui.ts` seam. These helpers do not Save, publish, issue HTTP or contact a renderer.
2. Add Step inserts a stable-id segment immediately before Out. In and Out cannot be
   removed. Removing a Step used by a jump action or Update filter is refused. The frozen
   `stepCount(document)` remains the sole count projection; no stored count is introduced.
3. Keys are sorted by time; editing a key can replace its exact original time but cannot
   collide with another key. Time must be finite and inside the segment. Numeric/colour
   interpolation uses the frozen easing types; discrete properties require Snap. Cubic
   controls have finite coordinates and x controls inside [0,1]. The UI never evaluates
   intermediate graphic pixels; that remains R's runtime and the isolated preview.
4. Base-value lookup reads the existing transform and variant properties, including clock
   milliseconds. Unknown or unavailable properties fail rather than silently authoring a
   meaningless track. Changing a segment duration refuses to truncate existing keys.
5. Update transitions retain their field/current-segment filter and independent duration.
   They do not add a Step. Full document validation, aggregate resource caps and authoritative
   save/preview/export acceptance remain the frozen Rust boundary, not a claim made by these
   local input guards.
6. Scrub/play/pause/loop UI state must remain separate from authoring defaults and renderer
   truth. On resume, mounted controls must send only current lease/revision/editSequence/hash
   identities and never call program/standby APIs. That panel is not delivered here.

## Verification and limits

`web/ui/edit/panels/model.test.ts` tests Step placement/count, protected segment deletion,
sorted replacement keys, finite/bounded time, discrete Snap, opacity bounds, custom curves,
non-truncating duration and independent Update filters. It imports the frozen contract fixture
read-only. The initial RED was a missing implementation module; the completed helper suite is
exercised, not CEF/NDI evidence.

Timeline components, pointer/scrub state, panel exports, screenshots and real Tauri authoring
are NOT complete. Unfinished UI drafts are preserved outside the build for review on resume.
No evaluator, host clock, renderer pump/guard/lead, recovery threshold or tolerance changes.

## Alternatives considered

A stored stepCount can disagree with segment order. A frontend pixel evaluator can disagree
with CEF. Implicitly dropping out-of-range keys destroys authored work. These are rejected.
Rollback is to stop using this additive feature branch; no live state has been migrated.

## Resume implementation (2026-12-13, D-063)

`TimelinePane` and its track/action editors are now exported and mounted through the frozen
DraftPanelProps callbacks. In/Steps/Out, per-property tracks, typed keys, preset/custom easing,
Update filters and actions are real controls. Transport sends only the current isolated preview
lease/base revision/editSequence/hash. Missing or stale preview identities disable it. Scrubbing
is a preview request, not a field/default edit; U2 never draws substitute graphic pixels.

Pure models use the existing proxy-safe copyJson helper so Svelte draft proxies do not fail
structuredClone. Mounted tests cover reactive authoring and preview isolation. A separate
foreground Chromium/WebKit fixture drives actual controls and produces labelled component
screenshots, not Tauri/CEF/NDI or F6 acceptance. No renderer/timing/recovery path changed.
R owns the additive clock input-unit contract authorized in the recovery brief; U2 does not
change that contract or S1. The whole-seconds linked F4 remains K's real runtime gate.

## Ordered Save input flush

TimelinePane registers one local GuardProps guard with U1, then flushes its duration,
track/key, Update and action editors in order, awaiting parent reactivity between
replacement-document transactions. Invalid text refuses Save instead of publishing the
previous valid value. Source-value fingerprints, not unrelated editSequence changes,
reset the local inputs; changing a duration cannot discard a pending key value. The guard
stops on teardown or a changed document/base revision. Pending flags feed U1's dirty/export
eligibility. This does not add an implicit Save or a renderer evaluator.

## Round 2 scope (D3/D8)

E confirms that M5 Coded re-import does not replace an existing graphic version. There is
no Import-anyway link-warning branch; the W6 confirmation remains an explicit Save guard.
Clock field binding uses the dedicated valueField/runningField for scalar references;
explicitly indexed List bindings stay ordinary bindings. Scalar value binding preserves
Source and the optional ms/s unit. Unbind or a List rebind removes valueField and valueUnit
together, without manufacturing a new Source choice. Running references get the same
duplicate-removal rule without changing the value unit. No timing/evaluation path changes.

## Integrated offline cursor (D10, round 3)

TimelineProps consumes U1's canonical CanvasPoint/EditorScrubPoint types. Cursor input
emits document id/base revision/edit sequence plus segment/time through onScrubPoint even
with preview off or unavailable. This changes only UI evaluation position, never defaults
or renderer state. Live seek is still gated by the existing exact preview identity; play,
pause and loop remain disabled without it. Incoming identified points are refused when
stale or out of range. Segment selection emits its zero point. Without either a cursor
consumer or valid preview the range remains disabled, preserving the standalone boundary.
Tests include the actual U1 workspace receiver, no local structural cursor copy. R's
shared evaluator remains the sole interpolation implementation; U2 adds no geometry math.