# 0159. Save is publication: one transaction, one commit point, re-pin on the next load

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_832ef315, package E; round-2 order (a))
- **Related:** ADRs 0145 §9, 0146 §3–4, 0147, 0155, 0157, 0158; UI.md §3.4; D-058

## Context

ADR 0146 §3 says a Save publishes a validated, immutable OGraf version together with the
authoring document and that the commit point is one atomically replaced publication record;
§4 says the open show's items on that graphic use the new version on their next load/TAKE while
on-air instances keep theirs. ADR 0158 gave us the pure package builder and the single publish
path through the library. This slice connects them to the frozen `documentSave` route and to
playout, without touching the timing path or a channel.

## Decision

1. `editor::save::Saver` is the Save service, one per engine, built at startup from the editor
   store, the library, a staging folder outside the library root, the embedded runtime, a
   `Thumbnailer` and the playout slot. `save(id, base, candidate)` runs in this order and
   stops at the first failure: whole-candidate validation and id match → base revision check
   (a moved base is 409 with `currentRevision`, before any expensive work) → runtime
   playability → clean thumbnail capture → `package::build` (no font fallback: Save publishes
   what the designer sees, ADR 0147 §8) → `package::publish` through the library →
   `Store::commit` → announce to playout.
2. The commit point is `Store::commit(id, base, document, package_hash)`: a single record write
   that makes revision `base + 1` the saved base and binds it to the package hash. It re-checks
   the base atomically inside the actor; a conflict there leaves an unused immutable version in
   the library and changes nothing in the store. Everything before the commit is either
   in-memory or immutable, so a crash at any point leaves no half state: at worst an unused
   version. The manifest carries the revision (ADR 0147 §2), so every Save is a distinct
   version even when the content is unchanged.
3. Fail closed on the thumbnail. The `Thumbnailer` is the editor renderer role's clean capture
   (ADR 0145 §9: no reference, guides, handles or hidden filter). Until that role exists the
   engine wires `NoThumbnailer`, which refuses every capture with `thumbnailUnavailable`; Save
   then answers 422 `rejected` with the ADR 0147 checklist and plain Issues, and never
   publishes a placeholder.
4. Route. `PUT /api/v1/editor/documents/{id}` with `If-Match` is the frozen `documentSave`
   entry; it is mounted by `save_router` only when the engine built a Saver, so OpenAPI varies
   with editor availability exactly like the library routes (franky, round 2 Q2 (a); see ADR
   0157). The body is the whole Document; the answer is the saved `DocumentResource` with its
   `ETag`. Problems: 428 missing precondition, 409 conflict, 422 `invalid` or `rejected`
   (`checklist`, `issues`), 404, 503 unavailable, 500 `storage`.
5. Playout re-pin. The newest publication per stable library graphic id is a fact of the
   persisted library, not of the process: Save marks the version it published in the library
   index (`VersionEntry.published_at_utc_ms`, written through the same index write as an
   import), and `GraphicSource::published_version(graphic_id)` reads it. A version that was
   only imported is never a publication (ADR 0146 §4, D3). `PlayoutHandle::graphic_published`
   still announces a Save to the running actor, which keeps it in a map so an announced
   publication re-pins without a store read; the map is only a cache, and the actor consults
   the store whenever the map has nothing. Resolution happens in exactly three places: when
   the message arrives (every rundown item on that graphic re-pins at once, and a hidden
   preload of the old version is refreshed), at the top of `cue`/`take` (an item whose version
   moved re-pins before the preload comparison, so a TAKE without a preload loads the new
   version), and when a show opens (a show saved before the publication, even before an engine
   restart, re-pins on open). Engine start still replays the document store's publications
   into the cache (`Saver::announce_publications`), which also covers versions published
   before the index carried markers. The re-pin is
   `Show::store_graphic_version`, a non-journalled change like `store_on_air`: outside undo
   history, so undo can never resurrect a stale version. The on-air instance keeps its pinned
   version: nothing is sent to a channel. A published hash the library does not hold is logged
   and ignored; the item keeps its version.
6. Not in this slice: the editor renderer role itself (order (c)), the `setPresentation` and
   reference routes (U1's contract commit 7cb2608, order after (c)), import-side
   Designed/Coded classification, ZIP download.

## Verification and rollback

`editor::save::tests` run the transaction on a real store and library with a fake capture:
publish + commit + current version; moved base before capture; invalid id; unknown document;
no capture, no renderer, stub runtime and missing asset each commit nothing. `tests/editor_http`
exercises the route over TCP with the production `NoThumbnailer`: 428/409 first, then the
`rejected` body with checklist and Issues, draft still at revision 0, library empty.
`playout::tests::publication` runs the rig: on-air + cued old version, publication re-pins the
item (same on-air instance and generation, preload refreshed), next TAKE plays the new version
from the preload; TAKE without a preload; unknown hash ignored; a show opened after an engine
restart re-pins to a publication made before it (the store, not the map, is the source); the
model-level change is not in the journal. `library::tests` show the marker persists across
reopen and that an import is not a publication.

Rollback: remove `editor::save`, `save_router`, `Msg::GraphicPublished`,
`store_graphic_version` and `ChangeKind::VersionResolved`; the builder, library and renderer
are untouched.

## Alternatives considered

Comparing versions inside `cue`/`take` against the library's current version (rejected: an
import must never move a rundown item, ADR 0146 §4 and D3; only an editor publication does).
Journalling the re-pin (rejected: undo would bring a stale version back on air). Publishing a
placeholder thumbnail when no renderer is available (rejected: ADR 0147 fails closed).

## Native transfer (U2, D12b) — capability approved; PR remains proposed

Original proposal: 2026-12-13. Caleb explicitly approved the ADR 0146 §2 native
Reveal/export-folder capability and rfd picker on 2026-12-14, relayed by Rayleigh
on card t_832ef315. D12/D12b engineering instructions alone had not approved it.
Approval is conditional on the picker not hanging the app: harden against the
app-modal NSOpenPanel suspect in the show-mini import freeze (ADR 0170, PR 17).
This is not PR acceptance or permission to integrate the current unhardened code.
The ADR's status remains `proposed (accepted when Caleb approves the PR)`.
The Save/publication decision above is unchanged.

1. `export_to_folder { artifactId, fileName, zip }` is one new Tauri command. It gets the
   managed engine connection from shell state, performs one bounded loopback
   `GET /api/v1/editor/artifacts/{artifactId}` accepting `application/zip`, and uses the
   existing session-header mechanism. The prepared artifact is authoritative for Designed
   and Coded exports alike: no current/latest lookup, version-hash mapping, caller URL,
   destination path, credential, or archive bytes are accepted from JavaScript.
2. `rfd =0.17.2` is a direct app dependency, defaults off, `xdg-portal` enabled for Linux.
   It opens the folder dialog inside the command. There is no Tauri dialog/filesystem/shell
   plugin, generic capability, or engine destination-path route. Cancel performs no fetch
   and no write. A filename is one portable component, at most 120 characters, no separators
   or `..`. Existing targets, including symlinks and racing targets, are never overwritten.
   Validate bounded ZIP entries (including local-header consistency, traversal, aliases and
   special file types), then write a private temporary sibling and publish with an atomic
   no-replace rename. Failure removes staging; returned errors name only a target basename.
3. Reveal uses the frozen `libraryLocation` GET and `LocationResource { resourceId }`.
   The new editor-only `reveal_editor_resource { resourceId }` command resolves that identity
   locally, then enters the existing confined OS-reveal implementation shared with
   `reveal_path`. The legacy command's data-directory restriction is unchanged. E2's actual
   location handler uses `library-<64 lowercase hexadecimal version key>`; the shell checks
   a bounded, read-only v1 library-index snapshot and a regular indexed version directory
   under the local library/data roots. No open/rescan/rewrite of a second Library, arbitrary
   path from JS, symlink directory, or unindexed version is allowed. An index over 64 MiB or
   unknown schema fails closed. The resource string is never a filesystem path in the UI.
4. The local `NativeEditorService` extends the frozen artifact-only intent with local
   filename/mode options; frozen A0 types and engine routes are not modified. It is created
   only with the app's existing Tauri detection. Plain browsers retain ZIP download and
   disabled native controls. Native Cancel leaves the existing export dialog/job unchanged;
   only an expected basename is shown on conflict, never raw native diagnostics. The new
   conflict wording remains explicitly provisional in `wording_needed` for Usopp.
5. Verification covers local HTTP artifact stubs, filesystem fixtures, no-replace races,
   cancel-as-no-op, opaque-resource confinement and app-present/browser-absent UI paths.
   Dependency deny and renderer licence gates apply to this proposal as to any dependency.
   Not yet exercised: native dialog (M2 run, D6 manual fallback), actual OS Reveal, Windows
   native execution, or end-to-end E2 route integration. UI abort/timeout suppresses late
   results but cannot interrupt an already running native dialog/write; native Cancel is
   the no-op path. This limitation must be reviewed before integrating the capability.

Blast radius: proposed desktop app bridge/dependencies plus editor transfer availability;
no renderer, output, engine route, on-air control or permission/configuration changes.
Rollback: do not merge `m5/u2-native`; `m5/u2-panels` and the integration branch keep native
controls disabled and retain browser ZIP export.

### 2026-12-14 round 9 source preflight — implementation blocked, not qualified

Read the installed rfd 0.17.2 source before replacing the picker. Source references
below are relative to that crate, not changes to its registry copy:

- `src/backend/macos/file_dialog.rs`,
  `AsyncFolderPickerDialogImpl::pick_folder_async` (lines 160–176), forwards the
  explicit parent to `ModalFuture::new`.
- `src/backend/macos/modal_future.rs`, `ModalFuture::new` (lines 77–103), takes
  the sheet branch only when `NSApplication.isRunning()` and a parent window
  exists. It dispatches `inner.begin_modal` on the main thread without waiting
  for panel completion. `InnerModal for NSSavePanel::begin_modal` in
  `src/backend/macos/file_dialog/panel_ffi.rs` (lines 37–44) calls
  `beginSheetModalForWindow_completionHandler`. This is the supported non-app-modal
  path for a live Edit window. Async alone is not an unconditional sheet-only
  guarantee: `ModalFuture::new` also retains its synchronous `run_modal` fallback
  at lines 104–118 if its application/window precondition is not met. The sync
  `Panel::run_modal` calls `runModal` even when a parent was supplied (lines 66–76).
- Windows `src/backend/win_cid/file_dialog.rs`,
  `AsyncFolderPickerDialogImpl::pick_folder_async` (lines 104–107), uses
  `async_thread` (lines 14–29): a separate `std::thread` runs the common-item
  dialog and returns via oneshot. `IDialog::show` / `DialogInner::show` in
  `src/backend/win_cid/file_dialog/dialog_ffi.rs` calls COM `IFileDialog::Show`
  with the parent HWND. This does not run Show on the app's main thread.

Two public-API gaps prevent claiming the full round-9 condition is closed by
changing just FileDialog to AsyncFileDialog:

1. `AsyncFileDialog::pick_folder` returns `Option<FileHandle>`, not
   `Result<Option<FileHandle>, error>`. The Windows folder implementation ends in
   `run(self).ok()` (file_dialog.rs lines 79–88), so actual COM creation/show/result
   failures and user Cancel are both None. Treating all None as Cancel would hide
   picker failures, contrary to the cause-specific reporting requirement. A fake
   trait test returning Err would not prove real picker errors can reach the UI.
2. The public future has no cancellation/dismiss handle. `ModalFuture` has no
   panel-closing Drop; its completion holds shared modal state until the user
   finishes. Windows' spawned dialog thread similarly continues if its receiver
   is dropped. Racing either future against a timer ends the caller's wait, not
   the native dialog. The current blocking filesystem worker is likewise not
   interrupted by dropping its join future. Do not claim timer-only changes fix
   the prior UI-abort disclosure, or release single-flight while native work lives.

Decision required before new hardening implementation/tests:

1. Recommended: explicitly scope a reviewed local rfd patch with sheet-only
   fail-closed startup, distinguishable Cancel/error, and native cancellation/
   dismissal. Pair with supervised export I/O and publication cancellation; retain
   the pinned crate identity/licence checks and add real backend error-path tests.
2. Approve a scoped platform adapter (AppKit sheet and Windows COM with explicit
   completion/error/cancel handles), with dependency/unsafe-code review. This is
   larger than substituting the current rfd API and is not silently introduced.
3. Keep native folder export disabled and use browser ZIP until that scope is
   decided. This does not qualify or complete round 9.

No new picker implementation, deadline-cancellation claim or operational evidence
is accepted by this source preflight. Native branch must not be integrated yet.
