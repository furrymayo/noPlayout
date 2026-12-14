# M5-U2 panels and local integration adapters

All five components are exported by `index.ts` against the frozen A0 props:
LibraryPane, DataFieldsPane, TimelinePane, CodedPane and ImportExportDialogs.
U1 owns their composition, the EditorService HTTP adapter, preview lifecycle and Save.
Panels return unsaved transactions; no panel publishes or contacts a Program channel.

Use the single `editorPanels` export for shell composition; `EditorPanels` is its inferred
type. Named exports remain compatible. FieldsProps/TimelineProps/CodedProps and the other
local prop types are canonical here; the shell aliases them rather than defining copies.
RegisterSaveGuard comes from U1's composition module; CanvasPoint/EditorScrubPoint come
from U1's canvas/evaluation module. No runtime shell import or shared-contract fork.

## Additional local props (do not edit frozen editor-ui.ts)

- ImportExportDialogs: `exportContext: {dirty, revision}` and `onSaveFirst`.
  Supply the actual saved revision and combine document dirty with pending panel typing.
  Missing/dirty/private eligibility prompts Save and cannot prepare/download. The user's
  Save button calls onSaveFirst; export never performs an implicit Save.
- LibraryPane / ImportExportDialogs: optional `native: NativeEditorService` from interfaces.ts.
  Leave absent until E's capability/bridge is explicitly approved. Reveal/folder controls
  then remain disabled with a visible plain reason. Never pass resourceId to a host-path API.
- DataFieldsPane: `linkService?: LinkImpactService`, `registerSaveGuard?: RegisterSaveGuard`,
  `onPendingChange?(pending: boolean)`. The guard flushes valid local field text, waits for
  parent reactivity, refreshes engine link impact and asks W6 only if something breaks.
  U1 must run every guard, in registration order, BEFORE taking its explicit Save snapshot.
  Any false cancels Save and keeps the draft. Store and invoke each unregister on teardown.
- createLinkImpactService accepts a Fetch-compatible LinkImpactTransport supplied by U1's
  configured engine HTTP client. It issues POST to the exported LINK_IMPACT_ROUTE with
  exactly {draft}, validates/normalizes E's response and supplies LinkImpactService.
  The wrapper returns a real Response (not an already decoded EditorResult). U1 owns
  origin/session/auth; the adapter does not read credentials or choose another policy.
  Saved labels, showId, variable type/format and resolves are retained. Unresolved saved
  uses stay in the popover but never count as new breaks. E alone computes compatibility.
  JSON response bytes are capped at 4 MiB, entries at 16384; malformed/oversize/cancelled
  requests refuse inspection/Save, never silently authorize it. Each request is independently
  abortable with the existing Operation deadline. See link-service.test.ts.
- FontImport is separately exported for U1's font controls. onImported receives an
  engine-validated FontRecord for one unsaved document transaction. No system-font list.
- TimelinePane and CodedPane also accept GuardProps (registerSaveGuard/onPendingChange).
  Supply the same ordered registry, and combine all pending flags with the parent's dirty
  state. Timeline flushes duration, keys, Update and actions before the Save snapshot;
  Coded flushes name/defaults only. Invalid input cancels Save. Sibling transactions do
  not reset another panel's pending text; teardown/revision changes cannot approve Save.
- CodedPane accepts linkedUses?: LinkedUse[] from E's read-only show facts. It displays
  tags beside the existing schema form, never field-definition or show-link controls.
- LibraryPane accepts raster?: Document['raster']. U1 supplies the configured project/output
  raster for New graphic. Absent it, the wizard default is 1080p59.94; no format picker is
  invented. Creation remains a private revision-0 document, never an implicit publication.
- TimelineProps accepts scrubPoint/onScrubPoint from U1's workspace. Offline range input
  emits the current document/revision/sequence/segment/time even with preview off; only an
  exact live preview identity enables renderer commands. Parent cursor changes are checked
  for segment/time and any supplied identity. Cursor updates never author a document.

LibraryPane includes import controls. A parent-owned ImportExportDialogs instance supplies
the global export workflow with saved eligibility; do not give the library's internal picker
an invented saved state. Local and portable graphic ids are deliberately different.

## Evidence and remaining boundaries

`*.test.ts` exercise pure rules and mounted controls against typed service fakes. The
`testing/review.html` entry and `testing/browser.mjs` are explicitly test-only; App.svelte
never imports them. The foreground browser runner requires an evidence directory argument,
uses installed Playwright Chromium/WebKit and captures 1920×1080 labelled component scenes.
Its download contains explicitly labelled fixture bytes, NOT an OGraf package. It proves
browser controls/cleanup, not export validity, a native picker, Tauri, CEF, NDI or F1–F7.
Usopp owns visual approval; K owns full authoring/pixel/hardware acceptance.

TODO(M5-E): approved resource-id reveal and folder materialization. See STATUS.md.
Live endpoint transport composition is integrated; operational qualification remains
separate from the recorded response replay. The native disabled
state is explicitly required by the resume ruling; no successful placeholder is provided.

No shared contract, parent/store, existing importer, S1, timing code or dependency changes.

Round 2: D3 is resolved (no Coded version replacement, hence no Import-anyway branch).
D8 clock bind/unbind uses dedicated scalar references and ordinary indexed Lists without
duplicates or orphan valueUnit. Source remains the user's choice. Existing incomplete
data-source settings still require a valid value before authoritative Save.
testing/link-impact-cases.ts is source-derived from E's Rust wire tests, NOT live captures.
D11 accepts these named source-derived fixtures for this slice. Actual recorded E-body
replay becomes an integration gate after E reaches m5/edit; it is not a U2 build blocker.

Round 5: E's eight recorded API-rig responses are now present in
fields/__fixtures__/link-impact with byte-identical source provenance. Adapter tests use
them for all covered success/break/error cases; source-derived mutations remain labelled
for uncovered edge behavior. The old interaction-fixture exports stay compatible with
U1-owned tests, not a substitute for these adapter recordings. Operational playout,
native picker and CEF/NDI qualification are still separate.

All U2 file controls reuse U1 FilePicker: existing input ids remain hidden, with visible
app buttons at {inputId}-button and chosen basenames at {inputId}-name. Cancel/empty
selection preserves handler state. compact-browser.mjs drives the real Edit shell at
1280x800 with long Library names and a long basename, measuring containment and native
input invisibility. It uses typed test services and never opens a native picker.
