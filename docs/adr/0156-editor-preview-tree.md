# 0156. The editor preview tree: one lease, one niced process tree, a 1 Hz guard, torn down whole

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_832ef315, package E; round-2 order (c))
- **Related:** ADRs 0145, 0146, 0155, 0157, 0159; UI.md §3.4; D-058; franky D5

## Context

ADR 0145 decided that Edit mode previews run in a separate renderer process tree, with its own
lease, memory budget and OS priority, never in a channel's renderer and never on the timing
path. ADR 0159 left Save failing closed with `NoThumbnailer` until that tree exists. This slice
is the engine side of 0145: the supervisor, the lease routes, the health block, and the
renderer's `--role editor` dispatch. It does not implement the renderer's editor role itself
(load/seek/play/capture/frame relay); until that exists the renderer refuses the role at start
and every lease ends `failed` with the UI's plain wording.

## Decision

1. `editor::preview::PreviewHandle` is one supervisor per engine, built at startup next to the
   Saver and shut down before playout at exit. It owns exactly one lease and at most one
   renderer tree. It is not a channel supervisor: no program ring, standby slot, timing state
   or recovery threshold is read or written, and nothing here runs on a frame path.
2. Lease model, as 0145 §2 with D5: one lease at a time; a second Start while one is active is
   409 `leaseHeld` ("Another view is already previewing. Close it to preview here."); renewal
   every 2 s by the UI, expiry after 6 s without renewal, no idle grace. Expiry, Stop, crash,
   over-budget and engine shutdown all tear down the whole tree (browser plus CEF helpers, via
   the existing `children` process-group kill). A failed or stopped lease never restarts: a
   retry is a new Start with a new `leaseId`.
3. Launch. The tree is `noplayout-renderer --role editor --cache-dir <data>/cef-cache/editor`,
   started through `children::launch_within` with the renderer's own hello bound and a CEF
   cache directory separate from every channel's. The renderer's `Options` is now an enum
   (`Channel` / `Editor`) so the editor role is dispatched at the top of `run()` before any
   ring, begin-frame thread, standby or paint probe exists; it cannot fall through to the
   program path. In this build the editor branch returns an error naming the missing role, so
   the supervisor sees a clean start failure (`rendererStart`, "Preview renderer didn't
   start.").
4. Priority is set right after hello on the browser parent: `setpriority(PRIO_PROCESS, pid,
   10)` on macOS/Linux, `SetPriorityClass(BELOW_NORMAL_PRIORITY_CLASS)` on Windows. A failure to
   set it fails the lease closed (`priority`): a tree we cannot nice is not allowed to run next
   to air. The `Priority` trait is injected so tests can force the failure.
5. Memory guard. A `Meter` (production: `sysinfo` over the tree's pids) samples the tree's RSS
   at 1 Hz. Soft 640 MiB is reported in health; two consecutive samples over 768 MiB stop the
   editor tree only, with `memoryBudget` ("Preview used too much memory and was closed.").
   Combined RSS 6144 MiB is a report constant for K's co-load run (D5: ten consecutive samples)
   and is not enforced by the engine.
6. Health and events. `health.editor` is its own block (`state`, `leaseId`, `pid`, `rssBytes`,
   `priority`, `cefVersion`, `capFps`, `lastFailure`), published from `idle` the moment the
   supervisor exists and on every change; it is never a channel row. The events stream carries
   `editorPreview` frames with the same `PreviewStatus` the lease routes answer.
7. Routes. `previewStart`, `previewState`, `previewRenew`, `previewStop` from the frozen route
   table are mounted by `preview_router` only when the engine built a supervisor (OpenAPI varies
   with availability, as ADR 0157). A command body whose `leaseId` disagrees with the path is 422
   `invalid`; an unknown or ended lease is 404 `leaseGone`; no supervisor is 503. Load, seek,
   play, pause, loop, setData, setPresentation, capture and the frame stream are withheld until
   the renderer role exists; Save keeps `NoThumbnailer` until then (ADR 0159 §3).
8. Reference images (ADR 0162 §D4, franky D4.3). `editor::references::ReferenceStore` is a
   contained folder, `<data>/editor/references/`, beside the document records: never under the
   library, never read by `package::build`, never a runtime pixel (0145 §9 clean capture ignores
   references). Content-addressed by SHA-256: the same PNG uploaded twice is one file and one
   answer; a wire hash that is not 64 lowercase hex digits is 404 before any path is built.
   Limits are E's: one PNG (signature + IHDR checked, no decode; U1 converts other stills to
   PNG in the browser) of at most 16 MiB and at most 8192 px a side, a store of at most 1 GiB.
   When an upload would not fit, the least recently used references (last upload or download,
   a `{hash}.used` stamp beside each file) are evicted until it fits; the editor shows a
   missing reference as "choose it again". Only a file that alone exceeds the store is refused
   (507).
   `referenceUpload` (multipart `file`) answers `UploadedAsset {hash, asset: image/png}`;
   `referenceDownload` answers the bytes as `image/png`, ETag = hash, immutable. Both are
   mounted only when the store opened.
9. Renderer editor role, first slice (`noplayout-renderer/src/editor.rs`). `--role editor` is
   dispatched in `run()` before any program renderer setup and never returns into it. The
   module connects to the engine's control socket, says `Hello::Renderer` with the launch
   token and the build's CEF/Chromium versions, answers `Ping` with `Pong`, exits 0 on
   `Shutdown`, exits as soon as the engine connection is lost (a tree never outlives its
   supervisor), and ignores program-renderer messages (`Configure`, `Role`, `Activate`,
   `OpenPreview`, hang injection) with a log line. It opens no browser yet: the editor
   browser (page load at an immutable revision URL, 10/30 fps cap, frame relay in an editor
   namespace, lossless capture) is the next slice; until then a lease stays `starting` while
   its real, niced, sampled tree is up and ends on stop, expiry or shutdown. Thread QoS
   (0145 §5) is not set from inside the renderer: the crate has no `libc`, and 0145 forbids a
   new dependency; the engine's nice +10 applies to the whole tree and is what the kit samples.
10. Editor wire messages (franky round 4, Q2 (a)). The editor role is driven over the existing
    control socket with variants appended to `noplayout-proto`'s `Down` and `Event`;
    `PROTO_VERSION` stays 6 because postcard encodes a variant as its index followed by its
    fields, so appending cannot move an existing one. Two tests make the conditions checked
    facts: `protocol_6_encodings_are_pinned_byte_for_byte` pins the bytes of every protocol-6
    variant of `Down`, `Event`, `Up`, `MonitorUp`, `MonitorDown` and `MonitorSource` (a change
    there is a protocol change and bumps the version), and the program/standby renderer
    explicitly refuses every editor variant (`refuse_editor_message`, tested): `OpenEditor` and
    `CaptureEditor` are answered `EditorFailed` / `EditorCaptureFailed` naming the renderer,
    `CloseEditor` and `EditorCap` are logged; the output process ignores them like every other
    renderer-only message.
    - `Down::OpenEditor(EditorConfig { url, width, height, page_inc, page_token, cap_fps,
      monitor })`: the editor page (`/host/editor.html?session=<leaseId>`) at the document's
      FULL raster (0145 §3), the lease identity injected by script after load, never in the URL
      (E-046), the initial cap and the display relay's JPEG size.
    - `Down::CloseEditor` → `Event::EditorClosed`; `Down::EditorCap { fps }` (10 editing, 30
      segment playback, 0 while Edit is hidden: nothing painted or relayed); `Down::CaptureEditor
      { request }` → `Event::EditorCaptured { request, width, height, path, sha256 }` or
      `EditorCaptureFailed`. The PNG is a temporary artifact under the renderer's cache
      directory; its bytes never travel in a control message (0145 §9).
    - `Event::EditorLoaded { http_status }`, `EditorTerminated { status }`, `EditorFailed { why }`.
    The display frames themselves reuse the monitor relay byte for byte on a socket of the
    editor's own (`Launch.monitor`), so `preview.rs` is untouched (franky Q3 (a)); the editor
    namespace is the socket and the engine's editor frame route, not a new `MonitorSource`.
    In this build the editor role has no browser yet: it answers `OpenEditor` with
    `EditorFailed("this renderer build has no editor browser yet")`, a capture with
    `EditorCaptureFailed`, `CloseEditor` with `EditorClosed`, and the supervisor does not send
    `OpenEditor`, so a lease stays `starting` while its tree is up (franky Q1 (a)). The browser
    slice (own CEF client in `editor.rs`, paint slot, cap, relay, lossless capture) and the
    editor session route (`/ws/editor/{session}`, 0145 §11) are the next pieces.

11. Private editor session (`editor::session`, first delivered at 9d2428a). One session per
    lease, named by the lease id. R's `editor-protocol.ts` is mirrored in Rust and the shared
    editor-session fixture is decoded on both sides. The session authenticates the page with
    the lease incarnation/token under the existing host registration rules, forwards host
    actions and private commands with correlated replies, and keeps observations/errors
    separate from channel state. No program authority is granted by an editor reply.
12. Browser continuation (supersedes the browser-absence limits in §3, §7, §9–10 above).
    `editor.rs` owns its OSR client, handlers, scheduled message loop, newest paint slot and
    encode worker. The copied plumbing is marked `DUPLICATE-OF preview.rs (fold after PR #25)`;
    `preview.rs`, `cef_host.rs` and the program timing path remain unchanged. After Hello and
    successful priority lowering the editor supervisor sends `OpenEditor` with the lease's
    own page identity and full raster. Display uses 960×540 q80 JPEGs on a separate monitor
    socket, every paint under credits; no viewer sends cap 0, a viewer cap 10. Playback cap 30
    is supported by the role but awaits the supervisor command integration.
    - Cap 0 calls `was_hidden` and suppresses copying/relaying queued display paints. Returning
      to a nonzero cap shows the browser at that rate. No periodic invalidate is introduced.
    - PNG capture is encoded off the CEF UI thread, full raster, unpremultiplied RGBA, with its
      SHA-256 and private temporary filename reported over the existing editor control event.
      The first real-CEF regression exposed an already queued pre-command paint being captured
      by a simple immediate invalidate. A capture now first crosses two page animation-frame
      callbacks and an internal console rendezvous, then arms the next OSR paint and invalidates
      the view. The marker accepts only the currently arming request; a timed-out marker cannot
      arm a later capture. This is an editor-only adapter, not a program-pump change. It is
      tested with actual visible → hidden → visible paints, not a rAF-only success assertion.
      Hidden capture times out instead of returning an old image; the caller must make its
      serialized capture visible and restore the prior cap. Capture consumers and retention
      are not yet wired into the supervisor/HTTP routes.
    - Close waits for that browser's close callback before reusing its shared paint state;
      shutdown closes the browser before shutting down CEF. Renderer failure events tear down
      only this supervisor's tree. Control disconnect still exits the editor process.
    - Real CEF also exposed that generated custom-element constructors must not add child nodes.
      E's sole generated class now creates the runtime lazily in `load`, after the native loader
      constructs the element and installs R's editor hook. Preview and export use the same
      generator; runtime bytes and frozen interfaces are unchanged.
    - This is a browser/relay checkpoint, not the completed preview API. `Phase::Starting`
      deliberately remains until validated draft load and causal frame identity are integrated.
      No new transport/capture routes are advertised as working; Save still fails closed through
      `NoThumbnailer`. The separate frame/identity watch cells are internal scaffolding, not a
      claim that arbitrary last-observed page time identifies a JPEG's actual rendered time.

## Editor-owned causal BeginFrames (D13)

2026-12-14 — implements franky's D13 ruling in the editor role only, superseding the
timer-only editor statements in §12 and its old structural no-external-frame assertion.
The program/standby clients, pump/guard/lead, channel clocks and recovery thresholds are unchanged.

- `editor.rs` sets `external_begin_frame_enabled` on its own CPU OSR browser. Its own driver
  queues a ticketed page rAF and waits for the ready rendezvous before issuing one native
  BeginFrame. No successor identified BeginFrame is issued while that ticket still lacks its
  observation or paint; the cancelled-ticket discard-only drain is described below.
  Caps remain 10 editing, 30 segment playback, zero hidden. Before the page and a
  segment-bearing graphic are ready, bounded preflight probes issue no BeginFrame at all.
- E's generated element installs a local adapter only when R's existing editor mount hook is
  already present. It does not change the frozen runtime factory arguments or R's runtime.
  The private page's rAF wrapper records the browser-provided rAF timestamp around each callback;
  the adapter retains each uncoalesced observation with that timestamp. Playing samples must
  belong to the current rAF, never a previous observation. A paused graphic is refreshed within
  that rAF through its existing controller and current presentation. Ordinary OGraf hosts get
  no wrapper, controller exposure or sampler; preview/export still use the one generator.
- The editor console rendezvous carries the ticket, exact runtime document hash, draft inventory
  hash from the module URL, segment, finite nonnegative time and playback flags. Segment bytes
  are UTF-8 hex; the bounded parser introduces no renderer dependency. Full source raster and
  monotonic `frameSeq` are attached only when the ticket's observation and OSR paint meet.
  The metadata travels in appended `Event::EditorFrame` with the JPEG's exact monitor `k`;
  the JPEG wire shape and two-credit newest-cell relay are unchanged. This is private renderer
  metadata, not yet the frozen HTTP frame envelope's lease/revision/request binding.
- Page controls cancel the current ticket through a private console marker before changing
  runtime state; the internal paused refresh bypasses that proxy so it does not cancel itself.
  A command that lands between an rAF and its paint therefore discards that prior pairing.
- Duplicate, unsolicited, empty, cancelled and mismatched parts are discarded. A missing part
  after one second cancels that ticket and requests a discard-only drain; it does not open a
  new ticket over an orphan. The drain invalidates and issues one discard-only external
  BeginFrame: invalidation alone cannot commit a paint on an externally driven browser (caught
  by the capture regression on the full gate rerun). The cancelled ticket still occupies the
  gate and none of its pixels can be published. Failure to drain by three seconds fails only
  the editor browser; neither bound changes.
  Hidden/capture work cancels display attribution rather than labelling unrelated invalidations.
  `Event::EditorFramesDropped` reports the cumulative count to editor Health's `droppedFrames`;
  the supervisor never reduces the count on a stale smaller sample and resets it for a new tree.
- The real-CEF regression first caught a bootstrap deadlock: an empty pre-load rAF has no paint.
  Page readiness plus the segment-source preflight prevents issuing that unpairable ticket.
  The sustained-playback test uses a 10-second derivative segment, keeping five samples and the
  unchanged event deadline; original capture fixtures remain 500 ms and the frozen fixture is
  never edited. It verifies the first identified seek frame is exactly the target and five
  playing samples have strictly increasing time and sequence. This proves local functional
  progression, not 30 fps throughput, M2 co-load, pixel equality or the later HTTP/Save flow.

Tests: `editor::frame::tests`, standalone `editor-element-adapter.test.cjs`, the editor supervisor
drop-counter regression and four explicitly ignored `tests/editor_cef` tests (including the
transparent first seek at zero, which must have its own identified paint). The original
CPU/transparent checks remain; the obsolete external-frame absence check becomes a positive
editor-only external-frame check. All program-path exclusions remain, with explicit checks for
the editor's own host and gate. Rollback this section's frame driver/adapter/events together;
it does not require any program-renderer, credential, origin or app-capability change.

### D13 reliability hold — 2026-12-14

Do not interpret passing functional samples as stable lifecycle acceptance. Full reruns and
a repeated capture/control test intermittently completed all pixel/control assertions and
Close, then failed the unchanged supervisor's ten-second Shutdown deadline. With boundary
logging, the last line was the editor's "CEF shutdown begins", without "complete". That
narrows non-progress to the call into the existing shared CEF shutdown helper, not its cause.
Subsequent repeats passed, including two ten-run batches; they do not erase the failures.
The first native sample attempt produced no file and did not retain its result. The diagnostic now starts earlier,
has a bounded kill-on-drop collector and reports whether its output actually exists. No
native stack was captured in those later passing batches, and no root-cause fix is claimed.
The shared helper, all existing deadlines and the program/standby paths remain untouched.
The engine draft-load/running, frozen transport, D4.2 and Save-thumbnail slices remain pending.

## Transient loads and exact load-bound identity — 2026-12-14

Round 4 accepts D13 as a functional checkpoint and permits the higher slices to continue;
the intermittent shutdown is tracked, not an integration blocker. The real-CEF harness now
receives the exact editor-owned shutdown boundary as an existing Console event. Three seconds
later, if still alive, it discovers descendants with `pgrep -P` and starts concurrent two-second
native samples with explicit evidence files and bounded collectors. Thirty foreground close
repetitions did not reproduce the hang; no stack or root-cause fix is claimed.

The transient Load adapter accepts a validated sealed inventory plus the frozen PreviewIdentity.
It rejects a different lease, saved base, document/raster or non-monotonic edit sequence before
installation. JavaScript-unsafe revision/sequence values and unbounded/empty request IDs are
refused. Load installs the private bytes and returns Starting with their hash, never a Library
publication. No viewer means no page load work. When visible and registered, the actor queues
the ordinary host Load, then the editor's initial In seek at zero. The page's asynchronous
results run outside the actor so its own asset reads cannot deadlock behind Load.

The element adapter retains the original host Load's existing monotonic run/microsecond stamp
from `input.v_noplayout.ts`; it changes neither the clock nor frozen factory arguments. It also
counts successfully applied editor commands locally (private paused refresh does not count;
a refused command changes neither that count nor the last valid presentation). This provenance
travels with the same ticketed rAF/OSR pairing in an appended private `EditorFrameBound` event.
The accepted D13 `EditorFrame` encoding remains unchanged and is still emitted for its existing
observer; only bound events can promote the engine lease. No existing protocol variant moves.
Final protocol-version integration remains the parent's responsibility alongside PR #25.

Running requires the exact load stamp, expected command count, draft inventory/document hashes,
full source raster, valid segment/time and a newer frame sequence. This fences identical-hash
reloads as well as different drafts, rather than borrowing a cached picture's new request ID.
The core identity carries that exact sequence: the later frame route must match it to JPEG `k`,
not stamp the latest independently observed identity onto any cached JPEG. Replacement revokes
the identity immediately, disposes the prior private instance and assigns a new Load generation.
Stop/failure/expiry discard both inventory references and pending work; lifecycle status retains
only the last hash. No program instance, journal or authority changes.

Tests: Node adapter load-stamp/command-count/refusal regressions; pure bound-frame negative
controls; actor edge/Hello-not-paint regression; proto round trips; explicitly ignored real CEF
`editor_load_cef` exercises actual transient reads, hidden queue -> first identified zero paint,
same-hash reload, exact JPEG/identity sequence agreement, stale rejection and Stop revocation.
The earlier Stop-hash assertion first failed, then passed after identity was separated from
byte retention. This remains the internal load slice: HTTP commands/frame/download routes,
D4.2 server verification and real-renderer Save thumbnails are still pending.

## Transient draft assets (D14)

2026-12-13 — franky's round-2 ruling approves a renderer-readable transient inventory under
ADR 0146 §10. This reuses the existing private listener/loopback boundary unchanged; no auth,
credential, origin-policy or app-capability code is added. Only `http::private_router` mounts
`GET /editor/drafts/{leaseId}/{draftHash}/{*asset}`; neither the public nor shared base router does.

- `editor::drafts::Inventory` is sealed: construction goes through the same sanitized playback
  builder as export, never an arbitrary file map. The runtime module and sidecar remain identical
  to export. The transient manifest has no thumbnail, makes no thumbnail-rendered claim, and can
  represent revision zero. Export's full-raster thumbnail and nonzero saved-revision checks remain.
- Collection is capped at 64 MiB total, checked on each insertion, including modules, fonts and
  licence notices; it stops on the first over-bound entry. Inventory identity is SHA-256 over
  sorted, length-prefixed exact keys and bytes; replacing a draft cannot change bytes at an old URL.
- Reads are exact inventory-key matches, never host-path resolution. Allowed media are generated
  JSON/JavaScript, hash-named PNG/JPEG/WebP/GIF/AVIF/BMP assets, TTF/OTF/bundled WOFF2 fonts and their
  licence text. Claimed asset media types must match this allowlist. No HTML/SVG, reference-image,
  editor-state or arbitrary text path is admitted. References stay in the separate editor store.
- The preview actor owns one inventory on the lease. Every read and install checks the live lease
  and its deadline, even between metering ticks. Unknown, stopped, failed, expired and replaced
  identities read as 404. Teardown discards the bytes before waiting for the child. Both success
  and not-found replies are `Cache-Control: no-store`. There is no Library publication or on-air
  mutation, and no new upload/control endpoint. The later Load operation supplies this inventory.

Health correction in the same continuation: both status Health and the engine's editor Health
block report the last cap actually sent to the editor, or zero when no browser cap has been sent.
The supervisor regression checks hidden → viewed → hidden as 0 → 10 → 0, not a fixed 10 fps label.

Regression coverage uses the real private/public routers over TCP, exact module/image read-back,
unknown/traversal keys, immediate replacement/stop revocation and expiry with the supervisor tick
held beyond the deadline. A running fake program's show/on-air facts, command sequence and page
method inventory remain unchanged, and the real Library remains empty. Portable builder tests
cover sanitization, media allowlisting, immutable identity, module parity and incremental quota.

Rollback: remove the private route, `draft_asset`, `Inventory` and the lease's draft slot; the
published-package builder retains its original checks. No channel or program renderer is involved.

## Verification and rollback

`editor::preview::tests` drive the supervisor against the channel tests' fake child (the same
test double, one protocol): a lease launches a tree with `--role editor` and its own cache dir,
is niced, renews, and Stop kills the whole group; two over-limit samples close the tree and an
unrenewed lease expires; a priority failure fails closed and a crash ends only this tree; a
renderer that refuses the role fails plainly and the retry is a new lease; the sysinfo meter
reads this process tree. `tests/editor_http::preview_lease_routes_start_conflict_fail_plainly_and_stop`
runs the routes over TCP against a renderer that never says hello: OpenAPI lists exactly the
four lease operations, Start is `starting`, the second Start is 409, the lease ends `failed`
with `rendererStart` and the plain reason, renew is 404, a mismatched body is 422, Stop is
`stopped`, health follows. `noplayout-renderer` unit tests cover `--role editor` parsing and the
refusal before any renderer setup. `editor::references::tests` cover content-hash storage,
PNG/size/dimension refusals writing nothing, and wire hashes that never become paths;
`tests/editor_http::reference_routes_store_one_png_by_hash_and_refuse_the_rest` runs both
routes over TCP (upload twice → one file, download byte-identical as `image/png`, 422 for a
non-PNG / missing part / oversize dimensions, 404 for unknown, uppercase, short or traversal
hashes; document store and library untouched).

`tests/editor_cef.rs` runs the real bundled editor role against the real built editor page and
E's generated module from a shapes-only derivative of the frozen fixture (not F1–F7 authoring).
Its two explicitly ignored tests exercise registration, Load, seek/play/pause/loop, presentation,
960×540 JPEG delivery, full-raster PNG/hash and repeatable visible/hidden/visible capture, cap-0
silence, hidden-capture refusal, resumption and a successful Close/Shutdown. This is local CEF
functional evidence, not M2, NDI, starvation or cross-platform runtime acceptance. The new
`invalid_preview_rasters_are_refused_before_any_tree_is_launched` regression enforces the frozen
raster schema and pixel cap at the allocation edge without changing the contract.

Rollback: remove `editor::preview`, `editor::references`, `preview_router`, `reference_router`,
`ApiState::preview`, `ApiState::references`, the `editor` health block, the `editorPreview`
event and the renderer's `Options::Editor` arm. Channels, playout and the timing path are
untouched by this slice.

## Frozen Load and frame transport continuation — 2026-12-14

The preview route factory now mounts the frozen `previewLoad` and `previewFrames` operations
inside the existing user route gate. E2's mounts are unchanged. Load parses the frozen command,
matches body/path lease identity, checks the saved base and builds the same sanitized private
inventory off the async executor. One builder is admitted at a time (busy is refused, not an
unbounded queue). Its asset sources are content-hashed editor uploads and this document's
immutable Library versions; source bytes still pass the shared package validator. Uploaded
fonts retain local C1 consent; a package sidecar's own permission claim is not accepted.

Frame sockets consume the exact TEXT `next` credit and emit one frozen `MonitorFrame` JSON
TEXT per credit. Both independently arriving watch values must have the same sequence:
`EditorFrameBound.frameSeq == JPEG.k`. Missing/mismatched values are dropped, never relabelled.
Identity is checked again after off-executor base64/JSON encoding so a concurrent reload or
Stop cannot revive its revoked picture. The full source raster is metadata; the JPEG remains
960×540 q80. JPEG and total TEXT byte ceilings are the frozen A0 constants. There is no second
binary message, fetch URL, listener, auth rule or on-air path involved.

At most four frame viewers can hold encoding/send state; dropping a viewer releases its slot.
Each viewer holds a newest cell and one in-flight message, not a frame queue. Invalid/duplicate
credit closes the socket; a send stalled for two seconds closes that viewer. Monitor cell
closure on Stop/failure also closes the viewer, dropping its cap lease. These editor-only
resource bounds do not change any renderer pacing, program timeout or recovery test tolerance.

`frozen_http_load_and_credit_socket_relay_real_identified_paints` runs the real CEF renderer
through HTTP Load and the actual WebSocket, including no-credit silence, single-credit delivery,
monotonic exact identities, stale/mismatched Load refusal and Stop closing the socket. Unit
tests reject cross-lease/sequence/raster/size mismatches and bound viewers/builders. The old
OpenAPI assertion that Load was absent is replaced with positive Load/frames route assertions.
This is not completion of the remaining controls, Coded transport, capture downloads, D4.2
server verification, Save thumbnails or the M2/NDI co-load acceptance.

Rollback of this continuation: remove the two transport route mounts and module and the frame
viewer ceiling; retain the preceding load-bound actor checkpoint. No Library publication or
document record is created by Load, so no migration or stored-data rollback is needed.

## CEF-free control-loop unit seam — round 5

Linux and Windows link the pinned native CEF library directly. Unit tests that merely
return before browser startup still retain those imports if they reference `run_against`,
`main::run` or a value with native browser drop glue; their test process can fail at the
loader before executing any assertion. This is not a browser-open test failure.

`run_against` is now a thin production wrapper supplying the unchanged real browser to a
backend-parameterized control loop. The interface contains only protocol and standard-library
types. Socket connection, Hello/Ping/Shutdown, token validation, event forwarding, capture
timeout dispatch and editor loop control stay common. The production adapter forwards each
browser operation to its existing implementation; no pump or frame-pairing policy changes.

The unit backend is a `cfg(test)` zero-field type. Valid browser opens are explicitly refused,
capture without a browser remains a failure, and no paint/capture success is fabricated.
Malformed page tokens still fail through the same validation rule before backend admission.
The parse test preserves its option/error assertions but uses an extracted CEF-free environment
helper instead of production `run`. The real missing-framework assertion remains in a separate
macOS-only test of the production wrapper. Real browser acceptance stays in the packaged CEF
integration suite, not in this backend double.

Verification: a structural regression fails on the original direct production-loop references,
then passes with the seam; the renderer unit binary runs without staging CEF. Inspect that exact
unit executable with `otool -L` on macOS (no CEF framework); Linux/Windows loader/import proof is
still a CI requirement. No CI loader-path workaround or workflow change is part of this fix.

Rollback: revert the wrapper/interface/test separation only. There is no protocol, dependency,
data migration, program lifecycle or native browser configuration change to roll back.

## Designed command coordinator and frozen controls — round 5

The supervisor now admits frozen Designed seek/play/pause/loop/data controls through the
existing preview route factory. Path/body lease and command discriminant are checked before
actor admission. The actor checks the exact loaded base revision, edit sequence and draft hash;
Coded leases cannot use these controls. Invalid segment/time/data inputs leave the draft and
runtime untouched. Field value validation reuses the frozen document/default validation rules,
including bounds, choices, image membership and list items, without changing that contract.

Only one command is executing on the editor page. There is at most one pending seek and one
pending data update; transport, loop and presentation each have one bounded pending slot too.
Newer pending commands replace their same-kind predecessor, which receives a stale refusal,
not fake success. Cancelled reply receivers are dropped before replacing live intent or before
dispatch. Replacement and Stop cancel the old pending work. No unbounded history is retained.

Dispatch revokes the prior frame identity and advances the private successful-command counter
expected on the new load-bound paint. The HTTP response completes only after both the page's
successful result and that identified native paint, in either arrival order. The page's result
observation is never used as a substitute paint identity. An explicit atomic page refusal rolls
back the expected command count; disconnect or missing result/paint fails only the editor tree.
The existing editor session command bound is reused, not a changed on-air timeout or tolerance.

Unit coverage exercises validation, exact identity, newest-wins queue bounds, abandoned intent
and cancellation on replacement/Stop. A real-CEF test drives all five frozen routes and proves
running responses, exact seek time, loop/pause state, atomic invalid/stale refusals and an
unchanged stored document. PNG/download/Coded coordination, public presentation and production
Save thumbnails remain separate incomplete slices; no successful capture/Save is advertised.

Rollback: remove these five route mounts and their coordinator; retain the prior Load/frames
checkpoint. Controls change no saved document, Library version, on-air instance or data format.

## Round 7: public D4.2 presentation and approved CR1

The frozen `presentation` route now uses the same Designed command coordinator as seek/data.
Before dispatch, path/body lease, the exact loaded saved base, edit sequence and draft hash
must match. Element ids must exist and be unique. The private page receives that same lease
identity with `setPresentation`; completion still requires its own load-bound native paint
and command result. Filtering changes no saved document or OGraf/checkpoint state. A real-CEF
route test checks identity refusals, changed native JPEGs for hide/show and checkpoint invariance.
It is not the still-pending clean PNG capture/NDI pixel acceptance. Rollback removes the route
mount; the existing coordinator and ordinary Designed controls remain intact.

CR1 option 1 is approved by franky's round-7 ruling: a private `EditorController.resume()` and
private `resume` command will restore capture's previous playing transport without restarting
the segment. R owns runtime contract/implementation, page parser/dispatch and shared fixture.
E appends the Rust mirror only after the reviewed R commit reaches `m5/edit`. No public preview
command, program method, timing path or local frozen-contract fork is authorized by this ruling.

The native hide/show regression exposed that console-ready plus the first CPU OSR callback
can pair a new observation with the previous compositor frame. Round 7 therefore supersedes
the earlier single-flight editor association, not the program pump or any deadline: the editor
reserves eight physical rows below the document, writes a black/white 64-bit ticket plus
signature in the sampling rAF, and decodes that ticket from the actual BGRA callback. All rows
are cropped before JPEG/PNG; the public document raster and pixels are unchanged. The private
host layer height remains the document height. No exported runtime or public contract changes.

CEF can deliver paint N after BeginFrame N+1, so up to three independent tickets/observations
are admitted. Each keeps the existing 1-second discard and 3-second failure rules. Pixel bytes
join only their own ticket, not the current/latest observation. Commands cancel older tickets;
ids are never reused, and out-of-order completions cannot reverse the published sequence.
Empty samples release slots. Source-origin storage is bounded by the same three-ticket cap.
This adds bounded editor-only buffers and a small off-raster strip; M2 co-load must measure
its actual cost. There is no program/standby/output/shared-pump change, new dependency, widened
test tolerance, arbitrary sleep, or delayed-success shortcut. Unit tests cover bounds,
timeouts, cancellation, physical decoding and ordering. The native route test retains exact
hide/show JPEG restoration and checkpoint invariance as its regression.

### Round 7: Coded preview load/play

The frozen load-coded/play-coded routes now drive only the lease's private editor session.
Source membership in the local library and its metadata revision are checked before building;
the lease also pins the exact graphic id/version. The hash covers immutable source version
and canonical unsaved CodedMetadata. Defaults reuse the library's schema validator, with
manifest defaults filled before validation. Invalid types, stale identities and Designed
controls against a Coded lease are refused before effects. No Save/publication occurs.

E serves a private manifest/main wrapper through the existing transient asset route. The
wrapper subclasses the original default class and wraps its bound instance methods after
construction, including class-field methods. The original module, relative imports and assets
keep their immutable library URLs and bytes. The wrapper is not exported. No R-owned loader,
runtime/page file, frozen wire contract, authentication policy or program renderer changes.

Ordinary host Load/playAction(goto)/stopAction supply the source actions and original timestamp.
Only successfully resolved actions enable sampling; pending/refused/disposed sources cannot
supply a sample. Void OGraf success retains the existing host's meaning. The rAF sampler reports
loaded/in/step:N/out and elapsed host-control time from the original command stamp through
serverNow; this is explicitly not the arbitrary graphic's internal animation timeline. Native
pixels still require the same physical provenance strip, exact load stamp, command count,
version/draft hash, label, raster and increasing frame sequence. Commands invalidate older
native tickets before invoking the source. Acknowledgement alone never promotes Running.

The private coordinator admits one Coded action at a time (additional actions fail busy), with
the existing private command deadline retained until both acknowledgement and own paint arrive.
No deadline runs for a hidden not-yet-dispatched load. Same-hash reloads get new generations;
Stop/failure/expiry drop the wrapper and pending work. Finite step counts retain the existing
playout interpretation; missing means one, -1 means dynamic. No new timing/recovery thresholds.

Tests: Coded inventory validation/immutability/default/dynamic-step cases, completion arrival
orders/deadline lifetime, standalone JS delegation/void/pending/refusal tests and explicit real
CEF HTTP load/defaults/In/Step/Out/identity/pixel/refusal checks. The native test source uses
class-field methods. This is not a clean PNG or M2 co-load/NDI acceptance pass. Capture/download
and production Saver thumbnails remain TODO(M5-E), gated on R's integrated private resume.
Rollback removes the two route mounts and Coded coordinator/wrapper together; no stored bytes,
on-air instance or public contract must be migrated.

### Round 8: capture-backed Save and the remaining frozen capture routes

`preview/capture` serializes a private capture transaction on the existing editor actor. It
reserves the loaded lease before mutation, verifies saved base/edit sequence/draft hash and
the requested Designed segment/time, and excludes competing loads/controls until restoration
finishes. Stop, expiry and resource failure still end only this editor tree. Cancellation of
an HTTP waiter does not abandon the owned transaction; a failed restoration tears down the
private preview rather than leaving a temporary pose or inventory visible.

Designed capture seeks the requested pose, optionally removes private eye filtering, captures,
then restores the previous paused pose, loop, data and eye filter. Save temporarily installs
the candidate's default-data inventory, captures the first segment's terminal pose, and
restores the original inventory before replying. An idle supervisor starts and stops one
temporary lease instead. No extra editor tree or program/standby renderer is borrowed.
An expired lease whose tree/launch has not yet drained is unavailable to an idle Save;
capture admission refuses rather than asking Start to overlap its replacement tree.
Playing Designed admission remains fail-closed until capture rollback via R's reviewed
private `resume` is wired and qualified: `TODO(M5-E CR1)` marks the single restoration
call site. R's private wire/runtime arrived with the final integration merge; this round's
paused/paused-at-time scope does not claim playing rollback. It never substitutes
`play`, which would restart the segment. Coded capture-current observes a fresh paint and its
host-control label/time; it never seeks, pauses or otherwise calls the original graphic.

Capture-current does not replay unchanged Designed transport or eye filtering. At-time
capture likewise restores only the loop/filter settings it changed: loop is temporarily
disabled only for the inclusive terminal pose, which the frozen runtime otherwise wraps;
an already-empty eye filter needs no clear/restore pair. Each actual command still requires
its own identified paint. No command deadline or existing test-client timeout is relaxed.

The native PNG now consumes a physically matched ticket/Slot, not an unlabelled OSR callback.
The existing one-time ticket cancellation when capture starts is retained; cancellation on
every arming paint is removed, since it discards the very observations capture needs. A
private bounded proof beside the PNG carries that Slot's observation and load/command origin.
The supervisor checks origin, document/draft hashes, increasing sequence, raster, segment and
transport; Designed paused time is exact. No latest-observation stamp, protocol variant,
deadline/tolerance, shared pump, recovery, auth or capability policy is added or changed.

PNG/proof files are newly created (no overwrite or leaf-symlink following), owner-only on
Unix, and removed after verification or native failure. Tree teardown removes orphan spools
only after the editor child exits. Reads have fixed byte limits and reject symlinks. Private
download storage retains at most four PNGs, 64 MiB total, for five minutes; requests are opaque
lookups, never caller paths. The three frozen capture/capture-current/download routes share
the existing preview availability and user gates. Binary responses use `image/png` and
`private, no-store`. The missing-capture wording is a reported Usopp placeholder.

Production `Saver` now receives `ProductionThumbnailer` from engine startup. Asset preparation
is on the blocking pool, with one admission slot retained through capture/restoration even
after waiter cancellation. Failures log bounded causes and retain ADR 0159 Decision 3 exactly:
422 rejected/checklist, no placeholder, no stale image, no revision or library publication.

Verification includes provenance/old-paint/hash/pose negatives, artifact bounds/expiry and
contained cleanup, production unavailable-renderer refusals, native Save/PNG download and
paused restoration, and Coded capture without library mutation. Test-only RSS observation
runs concurrently with the existing capture event deadline; the production 1 Hz guard is
unchanged. Explicit CEF results, repeats and RSS samples belong to the round's evidence, not
an M2 co-load or NDI acceptance claim. Rollback removes the three mounts and production
thumbnail adapter together and restores `NoThumbnailer`; published immutable versions need
no migration.

### CR1 follow-up: playing restoration

This supersedes round 8's temporary playing-admission refusal, not its publication or
provenance rules. With R's reviewed private resume integrated, at-time capture and thumbnail
transactions restore the saved canonical segment/time by Seek, then issue private Resume
only if the saved transport was playing. Presentation/data/loop restoration completes before
Resume. Each command goes through the same scoped actor queue and requires its own identified
paint; an acknowledgement alone is not completion. The private element adapter advances the
resume command identity and invalidates older tickets, just as for the other controls.
Resume is not a public PreviewCommand or HTTP route, and Play/restart is never a fallback.

Capture-current still does not mutate transport. A playing Designed capture therefore binds
its new physical paint/origin rather than requiring the earlier snapshot's exact time; a
non-looping sample cannot move backwards. Paused time remains exact, and segment, paused/loop
flags, load/command origin, hashes, raster and increasing frame sequence remain fenced.
Transport changes during capture fail closed rather than publishing an unrelated pose.

Cancelling the caller does not cancel the owned saga. Closing the editor cancels outstanding
controls and the capture reservation; a cancelled Seek cannot dispatch Resume, and a cancelled
Resume never retries or restarts the segment. Failed rollback still tears down only the editor.

Opt-in `NOPLAYOUT_EDITOR_CAPTURE_TRACE` emits bounded native capture stages with wall and
monotonic-relative timestamps, ticket state, paint counts and credit state, without page data,
tokens or paths. It does not change the existing three-second watchdog, command deadlines,
test-client deadlines, pacing, priority or resource policy. Native failure history and causal
qualification belong to the follow-up report; a passing repetition is not a root-cause claim.

Rollback reverts this follow-up as a unit, restoring the temporary playing refusal while
retaining round 8's fail-closed capture-backed Save and R's reviewed integration. No published
version migration is needed.

### CR1 reliability follow-up: independent private PNG worker

The private PNG encoder no longer shares the display relay's blocking JPEG/socket worker.
An identified capture Slot otherwise can spend the entire existing native capture deadline
behind an unrelated monitor write. One PNG worker consumes the existing single capture cell
in the same editor process; admission, full-raster ownership and command/paint provenance
remain unchanged. Both empty worker queues stop under synchronized predicates and wakeups.
Display-bound acknowledgements still follow the actual display write, never PNG completion.

The blocked-writer regression exercises the real workers and PNG encoder, checks decoded
pixels and file hash, and requires completion before releasing the writer under the unchanged
capture deadline. This reproduces the product starvation class, not the exact historical
native failure. Original native evidence without stage/host telemetry cannot distinguish
that event's cause; successful frozen-binary comparisons are non-reproduction evidence only.
No deadline, retry, credit policy, frame pacing or shared program path changes.

## Alternatives considered

### Round 6: private-session time sync and diagnostics

`SessionBus::serve_socket` sends the existing host `TimeSync` from its existing `TimeSource`
every five seconds, after registration. The interval skips missed ticks and sends directly to
the socket: no sync history, extra task, or channel host-bus modification. The initial Snapshot
remains the first frame and provides the initial server time. Socket teardown drops the timer.

`SessionBus::on_up` retains one latest finite Beat and one peak lag per registered connection;
old connections/non-increasing beat counters cannot overwrite it. Accepted reconnection resets
the diagnostics. `SessionBus::diagnostics` returns a read-only in-process snapshot with engine
receipt time, reported lag, beat/RAF/applied counters and successful sync count/latest timestamp.
There are no credentials, wire/HTTP contract additions, recovery decisions or timing thresholds.
R can obtain it from `PreviewHandle::sessions().diagnostics(lease)` for the real editor matrix.

Paused-time tests cover missed-tick bounds; connection tests cover latest-only retention and
fencing. A new ignored real-CEF test proves periodic sends and actual page Beat/RAF progress.
It is not R's complete three-role matrix or a capture-reliability verdict. Rollback removes the
private timer/diagnostic fields and accessor; no stored state or on-air path requires rollback.

Running the preview in a channel's standby renderer (rejected by 0145: it would share CEF
memory and the recovery thresholds with air). Restarting the tree automatically after a crash
or budget stop (rejected: the UI decides; a silent restart hides the cause and can loop on an
over-budget document). Enforcing the combined 6144 MiB line in the engine (rejected: it is a
test-run acceptance line for the 8 GB M2, not a runtime policy; the engine would be killing the
editor for memory the channels use).
