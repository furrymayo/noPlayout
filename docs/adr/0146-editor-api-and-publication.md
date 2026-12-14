# 0146. Editor API contracts, revisioned saves and immutable next-TAKE versions

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §7 M5 tasks6/7/9/10; UI.md §3.2–3.5; ADRs0060,0123,0125,0126,0128,0129,0136,0143–0145,0147

## Context

The live control API has one problem shape, ordered events, persistent immutable library
versions and a client with generation guards. Edit needs its own document/preview operations,
not calls which can accidentally TAKE a graphic. U needs compile-time contracts before E is
runnable. Advertising stub endpoints in the public OpenAPI would violate no-fake-features.

## Decision

1. A0 adds shared Rust serde request/response types and route descriptors under
   `noplayout_core::designed::api`, mirrored by `web/shared/editor-api.ts`. It registers NO
   routes. E adds an `http/editor.rs` module through the existing user router and utoipa
   OpenAPI generation when implementations exist. No separate hand-maintained live OpenAPI
   snapshot claims endpoints already work. U can mock descriptors and response contracts;
   it must not put a successful-looking placeholder in a shipped UI.
2. New routes are under `/api/v1/editor`; existing `/api/v1/library` shapes remain compatible.
   The exact descriptor names/paths in code are normative. Logical surface:

   | Resource | Operations |
   |---|---|
   | documents | list/create, get/save by id, duplicate, rename, delete |
   | library | Designed/Coded list and metadata, thumbnail, warnings and usage count |
   | coded graphic metadata | revisioned name/default-data/thumbnail updates, no design edit |
   | imports | ZIP upload or portable folder entries; validation result with issues |
   | exports | prepare immutable artifact/checklist; download artifact or approved retry |
   | preview | start/renew lease/state/stop, validate+load unsaved draft, frame WebSocket, seek/play/pause/loop, data, capture/download PNG |
   | fonts | list plus bounded upload and fsType/licence verdict |
   | assets | bounded upload returning content identity |
   | location | local resource-id lookup for the existing app reveal bridge, never a write path |

   Identity is explicit: Document.id and the own-export manifest.id are the PORTABLE manifest
   identity. Existing library.rs maps that manifest id to a LOCAL stable UUID. They need not
   match. Designed library summaries supply documentId separately; U loads documents with it,
   not by guessing that local library UUID is the document id. DocumentEnvelope.id is the
   document id; library resource routes use the local library UUID. Reimport keeps manifest
   identity and follows the existing index mapping on each engine.

   Data bodies contain ids, content hashes, portable package filenames and document revisions,
   not an arbitrary host filesystem destination. ZIP and folder input have identical security
   and byte/pixel caps. Folder export materializes the engine's validated archive through the
   local app shell after the user chooses a destination; the engine never writes remote-supplied
   absolute paths. Any new shell file picker/export/reveal bridge capability is a separate
   Caleb-approved capability change, not authorized by this contract-only package.
3. `GET` returns document+revision and ETag. Save/rename/delete require If-Match; absent428,
   stale409, invalid422 with JSON-pointer errors, missing404. Create/duplicate return201 with
   a private revision0 draft/ETag; document listing can show it, playable library listing
   cannot until explicit Save publishes revision1. U previews unsaved edits against revision0
   exactly as against a later saved base. No empty library version is published by New.
   Save validates the WHOLE candidate before touching document, assets, package pointer or
   preview. One actor owns writes. Save publishes a validated immutable OGraf version as well
   as the authoring document; private staging/capture can fail before commit. Save is not
   “success” if its runtime package cannot be used. Use a single atomically replaced
   publication record containing document revision+package hash as the commit point; immutable
   blobs are written/synced first. Startup reconciles an interrupted transaction to old or new
   record, never a mismatched document/library pointer. Keep prior records for recovery.
4. Content-addressed library directories NEVER change. A loaded on-air instance retains its
   exact manifest URL/hash/assets/journal and is not reloaded, updated or disposed by Save.
   For NEW loads from a rundown graphic id, including a TAKE whose hidden preload predates
   Save, E resolves the newly published editor version at the actor boundary, invalidates only
   the stale preload if necessary, and loads that version before play. Do not accidentally
   reuse the old cue by matching only item id. The rundown's displayed/persisted resolved
   version updates through the existing actor/show event, while the on-air instance keeps its
   pinned old version. Already-saved shows resolve a newer editor publication on their next
   load/TAKE too; ordinary immutable historical URLs remain readable for recovery.
   E adds this narrow playout integration and tests it; U never manufactures a TAKE/recue to
   force publication. “Updated: used in N rundown items” counts matching stable graphic ids
   in the current loaded show, not instances or deleted/closed shows.
5. Library deletion retains the existing409 while any on-air instance or rundown item uses
   any version. Duplicate is a NEW graphic id with copied design/data/assets by content hash,
   not another mutable alias. Coded Save builds a new immutable package with changed manifest
   metadata/default data/thumbnail and unchanged code; no source editor is exposed. Unchanged
   code-based graphic fixtures are never rewritten to implement this feature.
6. Import issues are structured `{reasonCode,reason,where,technical?,schemaPath?}`. Plain reason
   and location are the default UI list; one technical line is permitted by §3.4, schema path
   is Details-only. Warnings do not prevent a playable import. Export checklist has distinct
   manifestValid/noExternalDependencies/thumbnailRendered/fontEmbedding results with
   pending/pass/warning/fail; “Export anyway” is available ONLY for the permitted font fallback
   warning, never an invalid manifest, external dependency or failed thumbnail.
7. Use existing `http::problem::ApiProblem` (`application/problem+json`, type/title/status,
   optional detail/errors and structured extras), not a second error dialect. Machine `kind`
   drives client decisions. Render-engine/raw OS diagnostics remain in Health/logs with
   redaction, not user titles. New wording absent from UI.md is explicitly held for Usopp.
   HTTP/body/time budget failures are bounded and logged with operation/resource/size/duration;
   no package bytes, token, user path or unsafe filename in title/log fields. Import robustness
   card t_f7999da5 is a dependency for the shared picker/upload behaviour; do not duplicate it.
8. U edits an unsaved draft; preview load supplies the whole validated Document, its BASE saved
   revision and monotonic editSequence. E keeps it transient/editor-only, computes canonical
   draftHash and never publishes a library version as a gesture side effect. New documents
   exist as private drafts until explicit Save. Preview commands carry lease id, document
   revision, draftHash/editSequence and request id. Preview responses/frames echo that identity
   and a monotonic frame sequence. Same saved revision can have many distinct draft frames.
   There is no program channel id/slot/layer
   selector in this API. Reject stale lease/revision409 before any effect; stop is idempotent.
   Restart rotates lease identity so a prior process cannot publish a new frame. Display JPEG
   and lossless capture artifacts are different types. Capture also reports actual raster,
   segment/time and content hash. Capture includes its target segment/time and clean flag,
   never relies on a preceding racing seek. Clean capture ignores editor eye filtering;
   ordinary display uses private setPresentation(hiddenElementIds). Reference/handles remain
   UI overlays, not runtime data. One capture/job at a time; queue bounded/newest-wins for edits.
   Export preparation echoes document/revision/request identity; download reports hash/length.
9. `/ws/events` retains its existing epoch/rev envelope and snapshot recovery. Add typed
   editorDocument/editorLibrary/editorPreview payloads; each has its own revision floor.
   A dropped editor event triggers a GET, not a channel reset. UI editor state is in its own
   `edit/store.svelte.ts`; no editor optimism can replace the authoritative Playout slices.
   Existing store/events adapters get only narrow registration wiring owned by U1. Another
   engine epoch retires pending editor saves/previews and requests fresh state.
10. HTTP routes reuse the existing scope/token/origin gates without modifying their policy.
    Mirror/editor page results never gain program authority. Show-file-location resolves a
    permitted library/document resource id within the engine data directory and invokes the
    existing restricted `reveal_path`; no generic read/write path API is added. If additional
    auth/credential/capability code becomes necessary, E stops for Caleb's explicit approval.
11. `web/shared/editor-ui.ts` freezes U1/U2 component callbacks and service interface alongside
    the wire contract. U1 owns composition/draft history/service; U2's panels receive a typed
    DraftContext and onDocumentChange(next,transaction), onPreviewData and preview-command
    callbacks. Document changes never publish; only explicit Save through U1 does. Stable
    library selection and coded metadata callbacks use the same narrow seam. No Svelte/store
    internals or second HTTP client are shared between the parallel packages. CodedPane also
    receives existing `LibraryGraphic` detail (manifest/schema/stepCount/current version).
    U1 fetches existing `GET /api/v1/library/{graphicId}` / ROUTES.libraryGraphic; no duplicate
    manifest schema or metadata GET dialect is invented.
12. Coded preview is explicit, not a fake Designed document. PreviewStart discriminates
    documentId from local graphicId+immutable graphicVersion. Dedicated load-coded accepts
    unsaved CodedMetadata, play-coded maps In/Step/Out to ordinary OGraf play/stop, and
    capture-current requests a NEW current paint without seeking. documentRevision on that
    lease means coded metadata revision; coded draftHash covers immutable version+canonical
    metadata. Coded code bytes never change. Arbitrary seek/pause/loop is refused for Coded.
    Status/frames carry sourceKind; coded segmentId is the engine's observed loaded/in/step:N/
    out label, timeMs is elapsed HOST CONTROL time since that command, NOT a claim about an
    arbitrary graphic's private animation timeline. CaptureCurrent returns that observed
    identity; Designed capture remains deterministic requested segment/time. U never applies
    Designed scrub/pixel acceptance promises to a coded source.

## Verification and consequences

A0 checks Rust/TS wire casing, descriptor uniqueness and shared fixture round trips. E must
exercise real routes, malformed bodies, stale revisions, disk failures on both sides of the
commit point, archive caps, slow renderer/capture failure and bounded cancellation. A read-back
must agree with committed response and next restart. Test Save while old version is on air
AND cued, then next TAKE uses new pixels; no on-air seq/picture change at Save.

No endpoint, authentication policy, persistent file store or application capability is changed
by A0. U uses the existing client/error handling and only adds live actions after E provides
the real service. A root-card decision, not a local mock, controls feature availability.

## Routes (E2) — 2026-12-13

The route implementation is split into `http/editor_library.rs` (and separate transfer/asset
modules as they land). Registration merges at `api_v1::router`, where `Arc<ApiState>` is
available; the existing document-only router keeps its public signature. This avoids changing
E's preview router or breaking direct document-router callers. Contracts remain frozen:
portable folder entries, opaque location resource ids, stale If-Match 409/currentRevision,
missing 428 and invalid 422 with JSON-pointer errors.

Coded metadata revisions come from the authoritative local index version count; imported
vendor metadata cannot reset them. New metadata versions carry the vendor key
`v_noplayout_editor_revision` to ensure even a repeated Save creates distinct bytes. Updates
copy the bounded package inventory through the existing schema validator/publication path;
code is not edited. Editor metadata requests share a per-library async write lock. Source
versions remain readable. A private document rename remains revision zero and does not publish;
a published rename uses the existing Saver, including its real-thumbnail refusal.

`Library::resolve_editor_location(resource_id)` resolves `library-<version-hash>` only for an
indexed, regular version directory immediately within the canonical library root. This id is
stable, non-path, and pins a version; it is not a secret or a credential. The HTTP reply contains
only the id, never the path. Native bridge integration is not included and remains approval-gated.

Portable imports are wired in `http/editor_transfer.rs`: ZIP uploads stream into the existing
RAII upload file; FolderImport entries are decoded with strict canonical RFC 4648 base64 into
private staging via `Library::import_portable_files`, then validated by `Library::import_folder`.
The existing count/per-file/total/path/case-collision rules apply. Unknown fields and malformed
multipart are problem responses. Round two moves the existing official offline manifest
validator into a diagnostic module (not a second validator): schema type/required errors,
missing main module, offline reference and invalid data-schema failures return structured
issues in deterministic file/pointer/code order without echoing invalid values. At most 256
issues are returned, including an explicit truncation sentinel; at most 256 custom-action
schemas are checked before a schema-budget refusal. Archive/staging failures without typed
manifest diagnostics keep a generic safe package issue. New diagnostic text is placeholder
wording pending Usopp. Valid own
exports hydrate the authoring actor without marking a new playout publication. Re-import is
idempotent for identical package bytes; changed bytes retain the prior immutable version.

Fonts/assets routes are now registered in `http/editor_assets.rs`. `editor::uploads::Uploads`
stores runtime uploads separately from reference images, under `<editor>/uploads`, by verified
SHA-256 with a 16 MiB file cap, 384-record cap and 1 GiB total-store cap. Save's default sources
read this store beside its staging directory; injected sources remain supported. The HTTP
upload -> ordinary Saver -> immutable package test uses a fake capture, not a CEF pass.

Round two decodes still PNG assets row by row with bounded decoder memory, CRC/Adler checks,
complete image data, exact IEND termination and the existing dimensions/pixel/file caps before
any upload bytes are persisted. The approved workspace png pin adds no new package versions.
The shared browser adapter normalizes JPEG/WebP runtime inputs through the existing image
decode/canvas-to-PNG path; all editor image-upload entry points use that adapter. No new UI
layout, words or server JPEG/WebP decoder stack is introduced.

Known limitation: unreviewed uploaded font records use a filename alias/normal/400 pending real
name/style extraction. Approved C1 now transports and persists explicit hash-bound redistribution
confirmation (ADR 0147); ordinary upload never implies permission. Reviewed bundled hashes keep
their independent verified evidence. WOFF2/TTC/malformed raw uploads are refused.

Uploaded PNGs can replace a coded thumbnail through the frozen `ThumbnailSource::Asset`.
The new immutable version adds a hash-named file and manifest thumbnail metadata. Additions
cannot overwrite any original code/asset file; traversal and collisions fail before publication.
Capture-id thumbnail sources still need E's capture-store integration and are refused meanwhile.
Declared oversize imports are rejected before reading payload bytes, in addition to the
existing streamed/extractor byte limits. Real HTTP tests exercise the existing access gate on
every E2 method/path and refuse renderer-origin writes without the launch credential; policy
itself is unchanged.

The round-two HTTP matrix covers absent/invalid/duplicate/stale revision headers for every
revisioned E2 route, plus missing resources, request caps, saved Designed rename/duplicate,
nonempty coded defaults and real rundown use/refusal. Invalid UTF-8 path parameters are
normalized from Axum's plain-text extractor rejection to a safe 422 problem at `/params`.
Bodyless collection reads have no revision or missing-resource case; multipart collection
uploads have no stale-revision or missing-id case. Those cases are inapplicable, not waived.

Known incomplete paths in this library slice: Designed deletion (fails closed pending
coordinated document tombstones) and capture-id thumbnail sources. These are not acceptance
passes. No auth/origin/capability or timing policy changes.
Rollback is to stop merging this additive feature branch; no existing package bytes are migrated.

## Alternatives considered

Mutating library files alters active graphics. Re-cueing from the UI as a save side effect
couples Edit to air. Arbitrary engine export paths extend remote filesystem authority. Hand
maintained OpenAPI stubs drift from actual routes. These alternatives are rejected.
