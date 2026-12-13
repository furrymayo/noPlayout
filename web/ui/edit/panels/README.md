# M5-U2 panels and local integration adapters

All five components are exported by `index.ts` against the frozen A0 props:
LibraryPane, DataFieldsPane, TimelinePane, CodedPane and ImportExportDialogs.
U1 owns their composition, the EditorService HTTP adapter, preview lifecycle and Save.
Panels return unsaved transactions; no panel publishes or contacts a Program channel.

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
- LinkImpactService produces display-ready facts through U2's `formatLinkImpact` wording
  helper. E alone computes machine break codes. U1 maps E's exact network envelope into
  the stable types in fields/links.ts; it must not recompute S1 compatibility in Svelte.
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

TODO(M5-E): approved resource-id reveal and folder materialization, exact read-only link
impact route adapter and live endpoint integration. See STATUS.md. The native disabled
state is explicitly required by the resume ruling; no successful placeholder is provided.

No shared contract, parent/store, existing importer, S1, timing code or dependency changes.
