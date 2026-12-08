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
