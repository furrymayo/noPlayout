# 0170. Bounded OGraf import with cause-specific feedback

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky, card t_f7999da5
- **Related:** ADR 0060 (package library), ADR 0125 (API and diagnostics), ADR 0129 (HTTP client), ADR 0131 (toast/dialog queues and wording)

## Context

On the show mini (kit m1-506, a31aa0b), choosing an OGraf ZIP from a shared system
folder froze the app window. Copying the same packages to Downloads let the operator
import them. The root cause is **not established**. The parent card's diagnostic
system WKWebView, with the picker answered programmatically and the same engine,
read and uploaded the shared-folder packages and a Downloads package in about 30 ms.
That establishes that the post-picker path works for those files, not that the real
picker or the other-owner case works. No live operator profile was changed for this build.

The upload previously had no deadline or busy feedback. All request failures appeared
under "This package can't be used", even a silent engine; an unreadable File could
be misreported as a network error. The engine logged refusals but not start, completion,
received size or elapsed time. A stalled request could therefore wait silently forever.

The hidden file input is unchanged. In wry 0.57.4 its macOS picker runs through the
app-modal `NSOpenPanel.runModal()`. A picker decision and further diagnosis remain pending.

ADRs 0143–0169 are reserved by the parallel M5 contracts card. All fetched remote ADR
trees were checked before choosing the free number 0170. This is not a new product D-number.

## Decision

1. Permit one import at a time per UI module. `runImport` reserves the busy flag before
   its first await; Playout checks that flag **before** calling `pickZip`. A repeated
   press during the read/upload does not open another picker or start another upload.
   Immediately after a file is picked, show sticky `Importing <name>…` using the existing
   toast queue (`ms: 0`). Keep its id and dismiss it, clear timers and release busy state
   in `finally` on success, refusal, stale response, timeout or exception. The busy
   state covers the read probe, upload and bounded refresh only: it ends before the
   optional rundown add starts, so an add that never settles cannot retain the toast or
   the guard. Existing success and added-to-rundown toasts stay the same.
2. Before uploading, read `file.slice(0, 4).arrayBuffer()`, with a 10,000 ms read deadline.
   Rejection or timeout is `unreadable`. This is only a readability probe: do not check
   ZIP magic or duplicate the engine's package validation. The browser may be unable to
   cancel a stuck read; ignore its late completion without starting an upload.
3. Pass an `AbortSignal` through `importPackage` to `call('libraryImport', {body, signal})`.
   The upload deadline is `60,000 + 1,000 × ceil(file.size / (8 × 1024 × 1024))` ms:
   60 s for an empty file, 61 s through 8 MiB, 62 s for 8 MiB + 1 byte, and 124 s at
   the engine's 512 MiB compressed-size limit. The base allows engine validation/import;
   the size allowance gives large local packages more time without an unbounded wait.
   On our deadline, abort the controller and report `timedOut`, including when the
   HTTP client rethrows a raw abort error. Race the request against the deadline too,
   so a webview that does not settle fetch after abort cannot keep the UI busy forever.
   Once the POST returns OK, clear the upload deadline before refreshing the library.
   The best-effort refresh has its own AbortController and 10,000 ms bound, raced as
   well as aborted so an unresponsive fetch cannot retain the busy UI. Ignore refresh
   failure/timeout, release the busy state, then run the optional rundown add and the
   existing success toast: a slow list request cannot turn a published import into an
   upload-timeout dialog. The add is best-effort and has no deadline of its own; if it
   throws, log a console warning and show the plain `Imported <name>` toast (no take
   number) instead of a failure dialog, because the package is already in the library.
   Test-only overrides set the read deadline, upload base and refresh bound; they are
   not persisted operator settings.
4. Use cause-specific dialogs, each with the existing single Close button:
   - Engine refusal (`ApiError`, e.g. 422/413): retain `IMPORT_FAILED_TITLE` and the
     engine's title/detail verbatim, exactly as before.
   - `unreadable`: `IMPORT_STOPPED_TITLE`, with the file name and advice to copy it to
     a folder the operator owns, such as Downloads.
   - `unreachable` / `stopped`: `IMPORT_STOPPED_TITLE`, with the engine-not-answering
     message. Shell wording does not call engine state an "engine light", so this
     proposal simply ends with "Try again."
   - `timedOut`: `IMPORT_STOPPED_TITLE`, with the deadline in seconds.
   - `stale`: return null without a dialog, preserving the retired-engine behavior.
   - Other exceptions before the POST answers OK: retain the existing
     `ANSWER_NOT_UNDERSTOOD` fallback. A rundown-add failure after a successful POST
     never opens an import dialog (§3).
   New wording is marked `t_f7999da5: proposed, pending Usopp review` and included in
   the wording snapshot; engineering does not accept it on Usopp's behalf.
5. The engine handler logs exactly one `import started` at info, followed by exactly
   one terminal line: `import finished` at info (manifest `name`, graphic `id`, package
   `bytes`, handler `ms`), or `import failed` at warn (`stage=upload|import`, `reason`,
   package `bytes` received so far, handler `ms`). An inner fallible operation and one
   outer logging wrapper ensure early `?` returns use the same terminal path. Upload
   includes multipart parsing, staging and disk writes; import includes ZIP validation,
   publication and graphic-id lookup. Only the first `file` field counts as package bytes;
   count chunks before writing, and continue draining ignored fields as before. A mid-field
   disconnect is a multipart failure at the upload stage, not a package-validation failure.
   A progress guard created at `import started` logs one warn `import failed` if the
   handler future is dropped before an answer, using its latest stage, bytes and elapsed
   ms with `reason="request cancelled before an answer (client gone)"`. At stage `import`,
   append `"; the package import may still complete"` because the blocking import cannot
   be cancelled. The outer handler disarms the guard after logging a normal outcome,
   avoiding duplicate terminal lines. The guard retains the request's tracing dispatch
   so cancellation outside the future's poll scope still reaches the same subscriber.
6. Keep diagnostic reasons separate from public problem bodies. Before logging a failure,
   pass the reason through `diagnostics::redact_text(&reason, &[], home)`. Reuse the bundle's
   HOME/USERPROFILE discovery through one shared helper, also used by Health. Never add
   staged-file or data-directory fields. Redact the manifest name as well, since it is
   untrusted text. No new crate or package dependency is needed.

## Verification

Engine capture tests use the shared-writer subscriber pattern from `channels_error_tests`,
scoped to the handler future rather than a process-global subscriber. They assert one start
and one terminal line, levels, exact package size, duration, successful identity/name,
invalid ZIP at the import stage, a mid-field connection error after a verified partial
write at the upload stage, early missing-file/library returns, and fake-home redaction.
A cancellation regression streams a partial multipart file then stays pending forever;
after verifying the partial write, it drops the handler outside its subscriber scope and
asserts exactly one cancelled upload warning with the partial byte count. This test was
observed RED (only the start line) before the guard was added.
The existing socket-abort staged-file cleanup regression remains unchanged.

Web tests cover a never-answering fetch with its actual signal aborted at the deadline,
read rejection and a stalled read (including default and overridden bounds), network
TypeError, engine stopped, retired responses, sticky busy/success toasts, duplicate
imports, deadline arithmetic, ignored abort with a late response, and callback exceptions.
A stalled library refresh after a successful POST is aborted after its separate 10 s bound
(or a test override), with success feedback, no dialog and released busy state even when
fetch ignores abort. The success-after-stalled-refresh regression was observed RED before
the deadlines were separated. A throwing rundown-add callback yields the `Imported <name>`
toast with no dialog, and a callback that never settles still leaves no busy toast and
released busy state; both were observed RED against the importer that ran the add inside
the busy `try`. A mounted Playout test proves a repeated press does
not create another file input while busy and that picking is possible after cleanup.
The timeout and TypeError regressions were observed RED against the original importer
before the production change, not simulated with invented output.

## Consequences

- A very slow engine import of a huge package can now be cut off at the deadline.
  Aborting the UI request does not cancel the engine's blocking import: the engine may
  finish after the UI has reported a timeout. A later library reload shows the result;
  a late response must not add a rundown item or display a second success toast.
- A stalled library refresh can delay success feedback by at most 10 s after a successful
  POST; it cannot report the already published package as an upload timeout.
- The app-modal picker can still freeze the window. It is **not covered or fixed here**;
  this work bounds the asynchronous path only after a File is available. The diagnostic
  post-picker success does not establish a cause for the show-mini freeze.
- Reading four bytes does not establish that every later byte of a file is readable.
  A read failure after this probe may still appear as a fetch/network failure.
- The readability promise may outlive its timer, and an engine import may outlive a
  client abort. Neither can retain the busy toast or trigger a late rundown add.
- The optional rundown add runs after the bounded best-effort refresh and outside the
  busy state. The upload deadline ends at the POST answer, not after the refresh or an
  unrelated rundown edit. A stalled add delays the success toast but not the next import;
  a failed add leaves the package in the library without a rundown item, reported as
  `Imported <name>` plus a console warning (the operator adds it from the picker).
- Picker diagnosis, Usopp's wording review, Caleb's PR approval and any deployment are
  separate follow-ups. There is no picker plugin, auth change or new product decision.
