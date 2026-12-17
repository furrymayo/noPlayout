# 0164. Typed data-field authoring, bindings and custom-action input guards

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package M5-U2)
- **Related:** PLAN §7 M5 tasks 4/5; IDEA §5.2; UI.md rev 3 §3.2; ADRs 0140, 0143, 0144, 0146, 0150, 0163

## Context

Fields use seven plain UI kinds but must preserve frozen scalar/list and GDD contracts.
A field id is stable data identity, not a label. Editing a field can invalidate bindings,
clock inputs, Update filters and set-field actions. D-060 pauses the package before the
mounted data/action controls are delivered.

## Decision

1. `web/ui/edit/fields/model.ts` authors replacements against the frozen `Document`, `Field`,
   `Property` and `CustomAction` types. No copied document format, JSON editor, system-font
   list, data-source mapping or live network client is introduced.
2. New field ids are label-derived camelCase with a collision suffix. Label edits do not
   implicitly rename an established id. An explicit id change rewrites property bindings,
   clock value/running references, Update filters and set-field actions atomically. Duplicate
   ids are refused. Removing a referenced field is refused rather than losing references.
3. Local value guards preserve scalar types and explicit typed List defaults. Choice values
   must be declared, numbers finite and bounded, colours lower-case #rrggbb and images
   declared hash assets. Image creation without a declared image is refused; a future control
   must upload an asset first. Lists are never stringified as raw JSON.
4. Binding choices derive available properties from frozen `propertyKinds`. Enum bindings
   require every Choice option to belong to the enum. List selectors require an existing
   default index; non-list bindings cannot carry an index. Property ranges are checked for
   the selected default. The Rust validator remains authoritative at Save/preview/export.
5. Custom actions are either a stable-id jump to an existing segment or a set of an existing
   field to a type-correct value. Recovery-reserved ids are refused. No public editor-seek
   action or alternate time evaluator is created.
6. `web/ui/wording/edit-panels.ts` inventories approved UI.md strings and explicitly provisional
   additional wording for Usopp. Its presence is not design approval. No mounted control is
   exported in this paused checkpoint; local typing drafts, Apply/undo wiring, Advanced
   controls and footer actions still need mount tests and review on resume.

## Verification and limits

The new model suite exercises all seven defaults and the real frozen GDD projection, unique
ids, explicit-id reference rewrites, invalid bounds/choice/image/action values, scalar versus
List bindings and enum incompatibility. It does not execute JSON Schema in TypeScript or
replace Rust validation. No existing test, fixture, shared contract or dependency changes.

Data-fields/Actions components, every compatible binding control and rendered GDD/default
export evidence remain incomplete. Coded metadata/default forms and font UI are also not
part of this checkpoint. No F5/real-window/CEF/NDI or Usopp approval claim.

## Alternatives considered

Renaming keys on every label keystroke breaks external data clients. Implicit conversion of
numbers/lists to text hides binding errors. Cascading deletion silently destroys design intent.
These are rejected. Rollback is to stop using the additive feature-branch helpers.

## Resume implementation (2026-12-13, D-063 and recovery D2)

DataFieldsPane now implements seven typed forms, Advanced, scalar/List property selection and
custom-action footer commands through the frozen callback seam. Apply is one undo transaction;
local incomplete numbers are never sent as defaults. Its optional RegisterSaveGuard flushes a
valid pending field form before U1 takes its Save snapshot; invalid input cancels Save. The
optional onPendingChange lets U1 include un-applied typing in dirty/export eligibility.

UI.md rev 5.1 §3.6 W1–W7 is rendered from engine-computed facts: quiet tags/popover and Advanced
id warning, inline W4, unsaved/deleted-field banner W5b and W6 Save confirmation with Cancel
focused. W5's delete-dialog body is conditional in the design: field deletion has no confirm,
so U2 adds no new dialog and names the deleted field only in the banner. The scope line W7
states that only the open show was checked. Edit never links, unlinks, rewrites a show link or
places variable/link data in the graphic. Rename aliases used to keep a note beside the same
field until Save/undo are local presentation state only; they never enter the document.

E owns whether each link resolves with saved versus draft definitions. U2's normalized
MachineBrokenUse/formatLinkImpact is only a wording projection of already decided machine
codes and facts. It does not copy S1's resolver or format table. LinkImpactService remains
`inspect(document, signal) -> EditorResult<LinkImpact>` and RegisterSaveGuard returns its
unregister. U1 supplies a network adapter for E's exact route and invokes registered guards
in order before Save. No frozen editor-ui.ts or S1 code is edited here. Export never checks
links. E's D3 answer is no replacement in M5, so no Import-anyway branch is added.

The guard refreshes engine facts before each Save, refuses stale/failed inspection, resolves
Cancel on teardown/draft change, and never silently confirms. The inline query is cancellable
and debounced, separate from the renderer/host clock. Plain unknown-machine-code refusal and
Colour/Image-as-Text display cases have negative controls. Real Chromium/WebKit exercise the
warning/confirmation through a clearly labelled typed fixture; live E/U1 integration remains
an integration gate, not a mock promoted into hardware evidence.

FontImport is an additional U1-composable control: explicit redistribution confirmation before
TTF/OTF upload, WOFF2/TTC refused, and only an engine-allowed embedding verdict is accepted.
It never lists system fonts or manufactures embedding permissions. Unknown/forbidden verdicts
fail closed with provisional plain wording. Usopp still reviews every extra word and screen.

Sibling Save guards may replace a Document without changing this field. DataFieldsPane
therefore keys its local text reset to the selected saved field, document id and base
revision rather than every document editSequence. CodedPane uses the same optional guard
and pending notification for name/default data, leaving immutable code untouched, and
accepts read-only linkedUses for its tags. Both refuse approval after teardown or identity
changes. Regression tests cover simultaneous field/key edits, duration/key edits, invalid
keys/defaults, Update/action flushes and guard unregister on close. No shared contract changed.

Round 2 D8 makes bindField use a clock's dedicated scalar value/running references, never
two bindings for the same property. Source and existing scalar units are preserved. An
explicit List index converts to an ordinary binding and clears the corresponding dedicated
reference; value List/unbind also removes valueUnit. Invalid selectors do not mutate the
input. Existing referenced-field retyping still refuses incompatible references rather
than inventing a List index; Rust remains authoritative for a data Source with no value.

## Published link-impact response adapter (round 2)

E's dec20b5 Rust types and regenerated OpenAPI publish POST documents/{id}/link-impact
with strict {draft}. The U2-local createLinkImpactService consumes real Fetch Responses
through an injected existing engine transport; U1 retains origin/session/auth ownership.
It preserves nullable variable facts, saved labels, showId, format and resolves, and maps
only E's break codes to W1–W7. Already-unresolved saved links remain listed, never counted
as new breaks, including a defensive check against an inconsistent breaks array.

The adapter bounds raw response bytes to 4 MiB and each list to 16384 uses, validates wire
types/identities and accepts current-value details up to the existing 65536-character text
domain without truncation. Oversize/malformed responses fail closed instead of authorizing
Save with missing warnings. Cancellation aborts transport/body consumption, retires its
listeners, and cannot become an empty success. HTTP editor problems retain their envelope;
diagnostics log only operation/status. Missing-variable display is explicitly provisional
wording for Usopp. No new HTTP listener, route/auth policy or frozen contract is introduced.

Source-derived Rust-wire body fixtures and negative controls exercise this boundary.
They are not represented as recordings of a running E service; recorded-body replay and
U1's actual configured transport remain separate integration checks.

D10 removes U2's structural Save registrar definition: RegisterSaveGuard is imported
from U1 composition, with a compatibility type re-export. U2's canonical FieldsProps,
TimelineProps and CodedProps extend frozen props with the actual local seams; the shell
derives its component types from editorPanels/EditorPanels instead of parallel copies.
Deleting U1-owned structural copies and composing its configured transport stays U1's
change. D11 accepts clearly named source-derived fixtures for this slice; actual E-body
recording/replay is an integration gate after E reaches m5/edit, not a remaining U2 build
block. Test suite names explicitly state source-derived, not live recordings.

## Recorded route fixtures (round 5)

E's 5229303 API-rig recordings are now copied byte-for-byte into fields/__fixtures__/
link-impact. Adapter tests replay all eight response status/bodies, including every break
code and 404/422, and check success requests against the recorded drafts/paths. This is
real-router recording replay, not a claim of an operational playout capture. E normalizes
UUIDs in its recorder for determinism; U2 rewrites none of the payload bytes. Source-derived
cases remain labelled for uncovered null/unresolved, long-detail, malformed, abort and
resource-bound cases. U1's existing separate interaction-fixture exports remain compatible;
no U1-owned tests are rewritten here. Provenance/regeneration ownership is documented next
to the recordings. No production adapter behavior or frozen contract change is needed.