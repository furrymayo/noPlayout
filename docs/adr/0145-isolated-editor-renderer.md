# 0145. Isolated, bounded editor renderer role; air wins resource contention

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** E-025, E-040; D-010 (6), D-020/021/041/053/056/058; PLAN §7 M5 tasks6/9; UI.md §3.5; ADRs0013,0091,0124,0144,0146,0148

## Context

The M4 preview browser shares the standby renderer. D-056/D-058 record real starvation and
keep that preview off by default. An editor cannot borrow either program renderer or a
standby, and cannot infer a full-quality thumbnail from a downscaled JPEG. The reference M2
has8GB and runs noComms beside two playout channels. A fifth renderer costs more than a tab.

## Decision

1. E adds an explicit `--role editor` dispatch BEFORE entering the existing program renderer
   setup, but AFTER main's unchanged `cef_host::is_subprocess`/`run_subprocess` early return.
   CEF helpers must never recursively enter the editor browser-parent path. Its implementation
   lives in a new renderer `editor/` module. No program ring,
   external begin-frame thread, output process, standby slot or paint-probe is created by that
   role. It cannot receive Activate/Role promotion or access channel timing state. CEF helper
   processes remain part of that renderer executable and inherit its lower scheduling policy.
   Program/standby `cef_host.rs`, pump/guard/lead and existing `preview.rs` remain unchanged.
   If a shared CEF lifecycle needs extraction, E stops and asks franky; it does not refactor
   the timing path under this package.
2. A separate engine editor supervisor actor (`editor/preview.rs`), not a channel supervisor,
   launches one editor tree lazily when a visible Edit view acquires its lease. Only one view
   owns active preview; a second view may edit/save but receives conflict until the lease is
   released. A visible view renews every2s, lease expires after6s (crashed UI cleanup). Leaving
   Edit, minimizing/hiding the last Edit view or explicit stop closes the entire editor tree
   immediately. No idle resident CEF remains; 0-second idle grace is intentional. Drafts and
   revisions live in the engine, not that process. Return to Edit starts another tree.
3. Raster is the document's FULL format raster, not a720p surrogate. Svelte scales display
   only. Smaller raster can change line wrapping, shrink-to-fit and antialiasing and would
   invalidate the shape ±2LSB comparison. The default/reference gate is1920×1080;4K remains
   an explicit measured resource case, not a smaller silently substituted canvas.
4. Idle/static scenes paint only on damage/request; no periodic invalidate. While editing or
   scrubbing cap CEF at10fps; while segment playback runs cap at30fps (not59.94 by default on
   the8GB reference). Stop/pause returns10fps and no-damage idle naturally stops. Requests are
   coalesced newest-wins, at most one pending update and one pending seek. The cap belongs
   ONLY to editor-role CEF settings and command admission, never to the existing M4 preview
   browser. Full-rate editor playback is not needed for frame-accurate single-frame capture:
   lossless seeks use deterministic time at full raster. Increasing this cap needs co-load
   evidence and an amended ADR, not a UI silently driving60fps during a drag.
5. Lower priority: macOS editor parent is niced+10 and its UI/encode threads use utility QoS
   (helpers inherit parent priority); Linux nice+10, Windows BELOW_NORMAL_PRIORITY_CLASS,
   no real-time or above-normal thread inside the editor. Existing pinned libc/windows-sys
   facilities only. A failed priority application is logged and preview startup fails closed
   while air continues, not an ignored warning. The actual OS/helper priorities are sampled
   in the kit. E verifies available API/feature coverage before using it; no new dependency.
6. Proposed8GB budget: editor TREE (parent+all CEF helpers) soft640MiB, stop threshold768MiB.
   E samples at1Hz with existing sysinfo; two consecutive over-limit samples stop only the
   editor tree, retain drafts and publish failed. One critical system-memory-pressure event
   stops it at once; a warning refuses new heavy loads/captures. Admission refuses another
   capture/load when measured noPlayout+noComms combined RSS is over6144MiB. This leaves2048MiB
   of8GiB for OS/other work in the planning model. Summed RSS double-counts shared pages;
   it is a conservative tripwire, not a claim of unique physical memory. Export/import/image
   decoding run one at a time off the engine's async/action threads with bounded byte/pixel
   limits. Whole-tree disposal is the memory rollback, never standby shutdown.
7. This is an application-enforced ceiling, NOT an OS hard RSS quota on macOS. A hostile or
   badly behaved CEF page can allocate between samples and all processes share GPU/OS resources.
   Process separation, lower priority, admission and fail-closed guard reduce risk but cannot
   mathematically guarantee “never starve air.” K must measure the actual co-load. If the cap
   cannot hold on the M2, stop the co-air item and ask Caleb (options in A0 plan); do not claim
   that killing the editor AFTER an on-air recovery satisfies the requirement.
8. Frames use the monitor relay PATTERN (one newest cell, explicit credits, one in-flight per
   viewer), with a distinct editor namespace/lease, not channel program/preview cells. Display
   JPEGs carry accompanying frame identity (lease,sourceKind,document revision,draftHash,
   editSequence,request id,frame seq,raster,segment/time). Reference image/handles/guides are Svelte overlays. A stale frame never moves
   handles back to another document revision. No JPEG backlog or full-resolution encode on a
   real-time thread. The frame WebSocket is JSON-only: one text serialized MonitorFrame per
   picture; frameUrl is a data:image/jpeg;base64 payload, NEVER a host fetch URL or browser
   object URL. Cap decoded JPEG4MiB and whole text message6MiB. Client sends exact text `next`
   initially and only after presenting/dropping the prior frame; at most one in flight and one
   newest relay cell, no queue. Existing /ws/events carries lifecycle; no no_signal message
   on static idle. U1's AsyncIterator requests the next credit after its consumer completes.
   E/U1 validate prefix/media/length before decoding and retire stale identities. Display's
   base64/JSON overhead is bounded and measured in co-load, not claimed free. Release old
   image/data URL strings and buffers. PNG capture stays a separate binary download.
9. A PNG capture is a separate serialized editor request: freeze/seek to the requested canonical
   segment/time, wait for assets/fonts and a new repaint after that request, copy the FULL BGRA
   paint once and encode lossless PNG on the low-priority worker. Return its full identity and
   byte hash. Restore previous preview transport after the capture. Thumbnail uses In's terminal
   state with defaults, no reference/guides/handles/hidden-filter. Pixel acceptance requests clean
   playback frames, not editor overlays. Capture timeout fails that operation; no stale JPEG is
   converted to PNG and called lossless.8MiB control-frame limits do not silently truncate1080p
   BGRA: bytes travel through the separate bounded capture channel/temporary artifact, not
   existing1MiB control messages. E chooses versioned framing within its renderer/proto scope.
10. Document edits load the same generated module as export at a new immutable revision URL.
    Coalesce changes up to100ms, discard superseded loads, and only publish Running for the
    requested document after its fonts/assets and first correctly identified paint arrive.
    Initial implementation may reload for structural changes; pure data/seek uses controller
    messages, not source regeneration. An old load completion cannot become the current frame.
    Coded sources instead load the pinned existing module with metadata/default overrides;
    they are not compiled into a Designed document. Their In/Step/Out controls are ordinary
    OGraf calls. Capture-current requests fresh lossless paint without claiming seek fidelity;
    no arbitrary pause/loop/scrub is manufactured for code-based graphics (ADR0146).
11. Editor host sessions are separate from the playout channel bus. Their page uses the same
    HostRuntime, clock/timestamp envelopes and graphics loader, but a private editor connection
    and controller adapter. No `channel=1` mirror is repurposed to load a document. Editor
    Result/Beat/Checkpoint observations affect ONLY that session/Health and never commit program
    state or claim program authority. E owns session route/actor; R owns the editor page adapter.
12. State vocabulary: starting→UI's exact “Preview renderer starting…” text; failed→“Preview
    renderer didn't start. [ Try again ] · Details in Health”; running→frames/caption. Stopped
    is a hidden lifecycle state, not new product wording. A crash terminates ONLY this tree,
    invalidates its lease/frame identities, keeps saved/unsaved drafts, reports failed and
    waits for Try again (no rapid auto-restart loop). Health has separate editor GPU/CEF,
    PID-tree memory, priority, cap, last failure and page lag; the channel recovery row stays
    untouched. Resource-refusal wording goes to Usopp, not raw OS paths or exceptions.

## Measurement and acceptance (E implements; K judges)

` scripts/m5/co-load.py` samples at1Hz, identifies tree ownership by parent+birth identity,
counts exited/reused PIDs correctly, and retains raw process metrics, memory pressure,
swap-used samples, Health counters and receiver results. K runs release builds on the M2
in Aqua with noComms unchanged:10min Playout baseline (2×1080p59.94,4 program/standby renderers,
M4 previews off),10min Edit workload (F1–F7 selections, text/image loads, drag/scrub/segment
playback, thumbnails),10min after leaving Edit, plus the required longer M6 soak later.

Fail: editor >768MiB on two samples, noPlayout+noComms >6144MiB sustained, ANY swap growth
or memory-pressure warning (D-021), any new on-air recovery attributable to editor, unexpected
child restart, or any existing pacing/NDI gate failing. Zero swapped growth is not relaxed
to an allowance. Editor errors/stops are explicit FAIL for co-air usability, not a pass because
air survived. Every phase records exact commit/profile/geometry/rate and noComms presence.
A Studio measurement is development evidence only, never the M2 budget verdict.

Proposed r8 harness interpretation (franky, 2026-12-15): the child-restart fail
signal is the sampled role-replacement counter defined in ADR0169's r8 amendment,
not a claim of complete OS child-lifecycle history. It counts one affected sample
interval once, samples at a target 1Hz, and fails closed on a successful-sample gap
over2.5s or missing/failed observations. Helper churn is separate informational
evidence. No detector, renderer pacing, recovery or resource threshold is changed.

## Alternatives considered

Sharing the standby repeats D-056's failure. WKWebView rendering loses Chromium parity.
A downsampled render changes font layout. Unbounded full-rate preview or work queues can
starve air even when the UI seems responsive. All are rejected. Separate-machine editing
is an escalation option for Caleb if measured co-air isolation cannot satisfy this design.
