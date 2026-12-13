# 0124. Preview browser in the standby renderer: placement, lifecycle across promotion and rebuild, rate and monitor path

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 round 2 package D2; decisions 1–7 of the package brief are
  franky's and recorded here as given), built by the D2 worker
- **Related:** PLAN §2.3 (renderer threads, CEF settings), §2.5, §2.10.2 (role pages), §2.13.3 (warm
  promotion), §2.13.3a, §2.14 (mirror roles register without a token), §4.1–§4.2 (`pages{program_url,
  preview_url?}`, monitor socket, `MonitorFrame` preview), §7 M4 tasks 3, 6 and 9; R14, R20; ADRs 0013,
  0015, 0062, 0079, 0080, 0091, 0106, 0107, 0119–0121; D-007 (preview shows the cued item alone), D-021,
  D-033, D-041; UI.md rev 4 §2.2, §2.9 ("Preview restarting…"), §6 (Health Recovery block)

## Context

PLAN §2.3 places one off-screen preview browser per channel in the **standby** renderer, at
`windowless_frame_rate = 30`, with its paints downscaled to 480×270 JPEGs on a non-real-time thread and
sent with credits like the output process's program tap. M2 built the monitor relay with a `preview` cell
and route but no publisher (ADR 0091 §6). Round 1 of M4 built the channel manager, host bus and settings
store the preview hangs off. This ADR records how the preview is placed, driven across promotion and
rebuild, rated and monitored, the Health Recovery data that goes with it, and the §2.14 tests run against
real CEF pages. The hard rule of the package: nothing on the timing path changes (pacer, paint selection,
ring, NDI send, the active renderer's begin-frame and paint rate, ADR 0106 guard, ADR 0107 lead).

## Decision

1. **Placement and rate, as PLAN §2.3.** One preview browser per channel, in the standby renderer
   only. `WindowInfo { windowless_rendering_enabled: 1, shared_texture_enabled: 0,
   external_begin_frame_enabled: 0 }`, `BrowserSettings { windowless_frame_rate: 30, background_color: 0
   }`: the preview free-runs on CEF's own 30 fps compositor timer whatever the program browser's drive
   mode, CPU `on_paint`, audio muted. Its paint handler (`noplayout-renderer/src/preview.rs`,
   `PreviewOsr`) copies CEF's BGRA buffer into a **one-deep slot** (newest wins) only while the browser
   is not closing, the renderer's relay socket is connected with a credit (the relay's credits, not a
   viewer's: like the output's program tap, the standby encodes and sends ≈ 15 JPEG/s whenever a cued
   graphic animates, viewer or not; the §7 budget is that no-viewer cost) and at least 66 ms have passed
   since the last paint offered (≈ 15 monitor frames/s, PLAN §4.1); otherwise the paint is counted and
   not copied. A closing preview (`ClosePreview`, `Role{active}`) copies and encodes nothing from the
   call until CEF's `on_before_close`, so a promotion's first milliseconds carry no preview copies. A time gate, not "every
   n-th paint": a static preview (nothing cued, a graphic at rest) paints once and that paint reaches the
   monitor. The **preview-monitor thread** (`preview-monitor`, not real-time) takes the slot, downscales
   to the configured monitor size and JPEGs it at quality 80 (`noplayout_pixels::monitor::Monitor::
   encode_opaque`: no checkerboard, alpha ignored, the page is black already) and sends
   `MonitorUp::Frame{k = paint seq}` on the channel's monitor-only local socket under credits
   (`MONITOR_CREDITS` to start, one back per frame; `preview-credits` thread reads them). The renderer
   connects that socket once at start (`NOPLAYOUT_MONITOR_NAME`, `Hello{Preview}` with its launch token);
   frames flow only while a preview browser paints. **Structural separation:** `preview.rs` holds its own
   shared state (`PreviewShared`) and its own CEF client/handlers; it imports nothing from the frames
   crate and never sees the program browser's `Shared`, so it cannot reach the ring, the begin-frame
   thread, the paint probe or `set_windowless_frame_rate`. A unit test
   (`preview_module_cannot_name_the_timing_path`) reads the module source and fails on any of those
   names; the forbidden list is the enforcement, the module boundary the design. `cef_host.rs` is
   untouched. The `TODO(M3)` in `main.rs` is replaced by the M4 description (web outputs stay M3).
   `noplayout-renderer` gains the internal `noplayout-pixels` dependency (already pinned; pure Rust,
   MIT/Apache + IJG, `cargo xtask licences` green on all four targets).
2. **Page.** `preview_url` is the engine's private renderer origin `/out/<ch>/preview` (stable across
   public rebinds, ADR 0121 §7). The engine serves it as a redirect to `/host/renderer.html?channel=
   <ch>&role=preview` so the built page's relative assets resolve; the host runtime also reads
   `/out/<channel>/<role>` from its path when the query is absent (`pageIdentity`), ready for M3's
   direct role pages. The page registers token-less as a mirror role (§2.14); its results are compared,
   never committed. Presentation only (§2.5): in role `preview` the loader shows the **cue slot alone**
   over a black page (D-007) and keeps on-air layers loaded but `display: none`, so seqs, results and
   beats match the program page while nothing on air is drawn; a take (`show(layer)`) hides the promoted
   instance. The app, not the page, draws "Nothing cued" (UI.md §2.5). **The cued item is shown as it
   will look on air** (franky, D2 review, final): in role `preview` only, once the cue slot's `load`
   resolves, the page calls the graphic's `playAction({skipAnimation: true})` locally, so the Preview
   monitor shows the item at its first step, like XPression's preview. It stays a mirror: the local play
   is not a sequenced action (no seq, nothing sent as a result, nothing commits), and because that copy
   now differs from the program pages' by design, the page reports none of that instance's results (so
   the engine's mirror comparison is never fed a step the program never took). A later `update` to the
   cued item is applied in the preview like every other action; when the cue slot is disposed or
   replaced the local instance goes with it (runtime `retire`). The program and standby program pages
   never do this. Served by `http.rs`'s `/out/{channel}/preview` route (added by D2; `http.rs` was
   outside D2's ownership list and the route is recorded here).
3. **Lifecycle.** `Configure` carries `preview_url: Some(..)` only when `active == false`; an active
   renderer never hosts a preview. The engine sends `Down::OpenPreview` when the standby's program page
   has registered and is `Synced` (supervisor tick); the renderer opens the browser on the configured URL
   at the channel format and answers `PreviewLoaded{http_status}` or `PreviewFailed{why}`. At a **warm
   promotion** the supervisor sends `Down::ClosePreview` **before** `Role{active}`; the renderer also
   closes any preview on `Role{active}` before it raises its program frame rate, and reports
   `PreviewClosed`. A preview whose render process dies (`PreviewTerminated`) is asked for again after
   2 s; a refused one after 5 s; an unanswered `OpenPreview` after 10 s. **Monitor state frames**
   (`/ws/monitor/<ch>/preview`, text, additive to M2's binary frames): `{"state":"restarting"}` at start
   and whenever the standby that hosted the preview is promoted, rebuilt or retired; `{"state":"ok"}` set
   by the relay itself when the first preview frame arrives ("frames flow again"; the supervisor never
   claims it); `{"state":"unavailable"}` when the standby is off (`NOPLAYOUT_STANDBY=0`, tests and S7a
   only; D-033 has no product switch). The current state is sent on connect and every change. **The
   preview route never sends `no_signal`**: the state frames are the preview's only "no picture" reason
   (a cued item at rest paints once, by design; a hung standby ends in `restarting` through the
   supervisor's rebuild). The app shows UI.md §2.9 "⟳ Preview restarting… Usually a few seconds. Air is
   not affected; TAKE still works." The program source's `no_signal` contract is unchanged. **Preview
   source ownership** (relay side, one home): the supervisor names the preview's source
   (`Hub::set_preview_source(channel, Some(standby launch token))` when it sends `OpenPreview`, `None` at
   promotion, rebuild and retirement); `publish` drops a preview frame from any other child (credit still
   returned), so a promoted renderer's last paint can never flip `restarting` back to `ok`. The relay's
   `Tap` accepts every live child's launch token at `Hello` (the output and both renderers share the
   socket; at most 8 remembered, oldest forgotten).
4. **Protocol 6.** `RendererConfig.preview_url: Option<String>` (appended), `Down::OpenPreview`,
   `Down::ClosePreview` and `Event::PreviewLoaded/PreviewTerminated/PreviewFailed/PreviewClosed` (appended
   variants) are additions and no existing message changes meaning, but postcard is positional, so the
   previous `RendererConfig` shape and this one are different wire shapes (tested: the old bytes do not
   decode). `PROTO_VERSION` is therefore **6** (franky, D2 review): a mixed install (an older renderer
   with this engine) fails at `Hello` with the existing plain mismatch error, never as a decode error on
   a later `Configure`.
5. **Health recovery fields** (UI.md §6 Recovery block; data only, the UI is a later package). Each
   `channels[]` entry gains `recovery` (camelCase): `standby: {state: ready | rebuilding | off | failed,
   eligibility: exact | ready-inexact | not-ready}`; `instances[]: {instanceId, generation, layer, cued,
   journalLen}` from the host bus's `inspect` view (journal lengths are counted in the actor, never cloned);
   `pages[]: {page: program-active | program-standby | preview, inc?, sinceLastMs, lagMs?, behindSeq}`,
   `sinceLastMs` = time since the page's last `Beat` (or registration), `lagMs` = the page's own receipt
   lag from its beat, `behindSeq` = bus `lastSeq − lastAppliedSeq`. Web mirrors and the editor join in
   M3/M5. `ready` is `eligibility.promotable()`; `failed` means a standby launch failed and none has
   succeeded since: it is **sticky** across the heartbeat retries, with `launchFailures` (the attempt
   count since the last success, 0 after one), so the Recovery block can show it; `off` is
   `NOPLAYOUT_STANDBY=0`. A non-2xx `PreviewLoaded` counts as a failed preview (asked again after 5 s;
   the renderer closes and reopens on a re-ask). Published by the supervisor once per tick with its
   view.
6. **§2.14 tests against CEF pages** (`crates/noplayout-core/tests/cef_authority.rs`, `#[ignore]`, one
   real 1-channel engine in harness mode each, one summary line each): (a) only the active commits, the
   standby applies the same seqs and its identical results leave no trace (one result per seq in the
   on-air journal, `mirrorDivergence 0`, `droppedResults 0`); (b) a result for an older generation after a
   re-take: the real host runtime never reports for a retired generation (the caller gets no result), and
   the engine's drop rule is hit by racing an instant `update` with the re-taking `load` so the page's
   answer lands after the generation is gone (`droppedResults` increments; seen on the first race here);
   (c) warm promotion at a seq barrier with six steps in flight and the active killed: every seq has
   exactly one committed result (the new active's or the engine's 504), none twice; (d) the replacement
   standby rebuilt by snapshot is eligible `exact` again and applies a data update and a step like the
   active with no mirror or replay divergence; (e) the preview page registers as a mirror with no `inc`,
   applies every seq, never commits, and its monitor shows the cued `bball-lower-third` as it will look
   on air (a non-black JPEG, the preview's local play; the bus saw only the `load`). All five passed on
   this Mac (M4 Max, macOS 26.3, CEF 156.0.31).
7. **Budget check on this Mac** (standby renderer process tree = browser process + CEF helpers;
   `cputime` delta over 10 s, RSS summed; one 1080p59.94 channel, mode A, no NDI runtime):

   | Build | Scenario | Standby tree CPU | Standby tree RSS | Active tree |
   |---|---|---|---|---|
   | cb0f6e8 (no preview), debug | idle | 2.3 % | 648 MB | 2.0 % / 644 MB |
   | cb0f6e8 (no preview), debug | cued graphic animating (hidden) | 2.0 % | 648 MB | 2.1 % / 654 MB |
   | this branch, debug | idle, preview open (black) | 2.2 % | 771 MB | 1.8 % / 649 MB |
   | this branch, debug | cued graphic animating in the preview | **102 %** (101 % in the browser process: unoptimised resize + JPEG) | 835 MB | 2.3 % / 661 MB |
   | this branch, release | idle, preview open (black) | 2.1 % | 765 MB | 2.0 % / 651 MB |
   | this branch, release | cued graphic animating in the preview | 6.6 % (4 % browser process, 2 % GPU helper) | 809 MB | 2.1 % / 643 MB |

   The preview costs about +120 MB RSS (one more CEF render process for the preview page, ≈ 87 MB, plus
   buffers) and, in a release build, about +4.5 % of one core while a cued graphic animates; idle it is
   free. Debug builds are not a measurement of this path. R14/R20 thresholds are judged on the M2 mini
   (D-020/D-021), not here.

## Consequences and verification

- Unit/integration tests (no CEF): the renderer's paint gate and structural test; the proto round trips
  and appended-field property; `encode_opaque`; the monitor relay's state frames, credits (a preview
  client withholding `next` gets no frames, the renderer is still credited, the program monitor is
  untouched) and the two-token tap; `/out/<ch>/preview` (307, 404 for an unknown channel, the page
  registers as a mirror); real supervisors with fake renderer children that run fake pages and a fake
  preview source (`fake-pages` rig): `preview_url` to the standby only, `OpenPreview` after `Synced`,
  state `ok` from frames, Health `ready`/pages/journal lengths with camelCase names; a promotion sends
  `ClosePreview` before `Role{active}` and the preview client sees `ok → restarting → ok` as the
  replacement standby's preview comes up; `NOPLAYOUT_STANDBY=0` gives `unavailable` and Health `off`.
  Web: vitest covers the preview presentation and `pageIdentity`.
- A cued OGraf graphic draws nothing before `playAction` (PLAN §2.7 cue = `load` only, ADR 0015);
  §2's preview-local play is what makes the Preview monitor show the cued item. Test (e) cues
  `bball-lower-third` and asserts a non-black JPEG.
- File ownership outside D2's list, recorded here: `crates/noplayout-core/src/http.rs` gained the
  `/out/{channel}/preview` route (§2); `crates/noplayout-core/src/supervisor.rs` gained
  `Supervisor::with_standby(env, health, output, standby_enabled)`, the constructor `Supervisor::new`
  now delegates to after reading `NOPLAYOUT_STANDBY`, so the no-standby path (`unavailable`, Health
  `off`) is testable without touching the process environment; `crates/noplayout-core/src/outputs.rs`
  gained the `recovery` field of `ChannelHealth` and `recovery.rs` a `Deserialize` derive on
  `StandbyEligibility` (both for §5).
- Review R-D2 #4 traced test (c)'s `mirrorDivergence` to the host bus, not the kill: with two `--goto`
  steps in flight the fixture reports whichever step was set last before its animation finished, so the
  active (60 fps) and the standby (10 fps) answered the earlier seq with different steps, the standby was
  flagged diverged and rebuilt, and the promotion then 504'd a step the graphic had run. `compare_mirror`
  now skips engine-synthesised commits (as `compare_replay`) and compares only the status class for a
  step result that a later step action on the same instance overlaps (read at compare time: a later step
  entry in the journal); a step disagreement with nothing overlapping it is still a divergence. Test (c)
  asserts no divergence, the original standby and at least one step pending at the kill, and no synthetic
  504.
- **Amendment (PR #12 CI, `conformance/weather`):** §2's "on-air layers loaded but `display: none`" is
  replaced by `visibility: hidden; opacity: 0` on the on-air slot (and on a cued slot a take promotes).
  `display: none` removes the layout box, and a graphic that measures its text in the DOM gets NaN
  geometry: lottie's SVG text in the weather example set `transform="matrix(1,0,0,1,NaN,0)"` on its
  first frame (`waitForFontsLoaded → renderFrame`, confirmed by instrumenting the preview page: the
  slot was `display: none`, 0×0, the page 1920×1080 and visible), a console error on every
  conformance run and a misrender the program page never produces. `visibility: hidden` keeps layout
  (as the program page's hidden cue slot already does) and paints nothing; `opacity: 0` stops a
  graphic's own `visibility: visible` from showing through. The preview browser's size and visibility
  were not the cause. The conformance harness's "any console error fails" rule stays: a preview
  console error is a real misrender of the cued copy, never noise. Cost: hidden on-air graphics now
  keep style and layout in the preview page (no paint); §7's budget was measured with hidden cued
  graphics on the program pages doing the same. Vitest (`browser.test.ts`) asserts the on-air slot's
  layout box is kept in role `preview`.
- Rejected: forcing preview repaints at the monitor cadence (`invalidate`) to guarantee frames: measured
  unnecessary (CEF's OSR timer painted an animating cued graphic 85 times in 6 s on its own) and it would
  repaint a static page 15 times a second. Rejected: an opaque black `background_color` for the preview
  browser (the page's CSS is the one home of "black in role preview"). Rejected: engine-side filtering
  of actions for the preview page (a take would leave a promoted instance running there with no way to
  hide it; presentation stays the page's job, §2.5).

## Amendment to §3 (2026-12-07, D-056)

- `ui.previewMonitors: true | false | null` is additive to settings v1; omitted/null means
  automatic (no version change/migration under ADR 0116).
- Read RAM once at startup with sysinfo: ≤ 8 GiB defaults off; larger/unknown defaults on
  (unknown logged once). `NOPLAYOUT_PREVIEW=0` remains a force-off measurement override.
- After successful settings commit/startup, the adapter updates the manager's shared watch.
  Previews stay closed until recovered settings apply. Preference-only PUT has no channel/output
  steps; failed saves never change the running preference. No new timing-path lock.
- Off closes only standby previews, clears retry/source ownership and sends
  `{"state":"unavailable","reason":"off"}`; on reuses synced/due/asked. Rebuild/promotion respect off.
- Health GET/events expose `engine.previewMonitorsEffective` / `previewMonitorsAutomatic`.
  Settings → General uses the effective checkbox and approved hint; no new dialog.
- Timing/thresholds and preview rate unchanged; visibility/rate optimisation stays deferred.

## Amendment to §3 (2026-12-08, D-058)

- Automatic (`null`) now resolves to **off on every computer**, whatever the RAM, until the D-056
  option-A fix (pause while hidden, ~10 fps cap when shown) ships. Explicit `true`/`false`, the
  General switch, persistence, Health fields and `NOPLAYOUT_PREVIEW=0` are unchanged.
- RAM is still read once at startup; `preview_policy::preview_default` is the single place to
  restore the D-056 > 8 GiB rule. Unknown RAM now also means off (logged once).
- Evidence: Windows CI on the same code, previews off 0 FAIL vs 8 and 11 at the old default
  (K4 "UI thread stalled", late paints held x4-x6). Timing/thresholds unchanged.

## Amendment to §1 and §3 (2026-12-13, D-056 option A)

Decided by franky (card t_a9efcb44, decisions 1–5 below are his and recorded as given), built by
the card's worker. The preview is made cheap: it pauses while nobody watches it and runs at about
10 fps when someone does. **Nothing on the timing path changes**: the pacer, paint selection, the
ring, NDI send, the active renderer's begin-frame and paint rate, the standby program browser's
rate, the ADR 0106 guard, the ADR 0107 lead, pump/hint logic and every threshold stay as they
are; `cef_host.rs` is untouched. **The D-058 default stays**: `preview_policy::preview_default`
and the General switch are unchanged, automatic still means off. Whether previews go back on by
default is Caleb's call after the mini evidence (`RUN-SHOW-API-PREVIEWS.command`, below).

1. **Cap (amends §1).** `PREVIEW_FRAME_RATE` 30 → **10** (`windowless_frame_rate: 10`): CEF's OSR
   timer drives the preview page's compositor and rAF at 10 fps. Graphics are time-based and the
   standby program page already runs at 10 fps. `PREVIEW_MIN_INTERVAL` stays 66 ms: with
   10 paints/s every timer paint passes it and it only drops out-of-band extra paints (a resize,
   the repaint on resume), so the preview monitor runs at ≈ 10 fps (PLAN §4.1 says so now).
2. **Viewer count in the relay (one home).** `Hub` keeps a per-channel `watch::Sender<usize>`:
   the number of connected `/ws/monitor/<ch>/preview` clients. `serve_ws` holds an RAII guard for
   the whole life of a preview client, so every exit path (close, error, abrupt drop, task
   cancel) uncounts it; program clients are not counted; an unknown channel is refused before
   counting. `Hub::preview_viewers(channel)` and `Hub::subscribe_preview_viewers(channel)` read
   it. "The UI reports the preview hidden" means the client closes its socket, which the UI
   already does (`whileVisible`: one preview socket while the tile is mounted, on the active
   channel tab, document visible); there is no new client message and no UI change.
   `Hub::clear_preview_frame(channel)` empties the preview cell and keeps the state, and the
   relay sequence is now a per-source counter (not derived from the cell), so a client that saw
   the frame before a clear never mistakes the first frame after it for one already sent.
3. **Protocol 7 (amends §4).** `Down::PreviewVisible { visible: bool }` is appended (last
   variant). An older renderer cannot decode it, so for the same reason as §4 `PROTO_VERSION` is
   **7** and a mixed install fails at `Hello`. Not answered. The output process ignores it as a
   renderer-only message.
4. **Renderer.** It keeps `preview_visible` (initially `true`, fail-visible: if the engine never
   says, the preview behaves as before). On `PreviewVisible{v}` it stores it and, if a preview
   browser is open, calls `Preview::set_visible(v)` and logs one stderr line (`preview paused (no
   viewer)` / `preview resumed (viewer)`); with no browser open only the value is stored, and
   `OpenPreview` applies a stored `false` right after the browser is created. `set_visible`
   sets a `paused` flag in `PreviewShared` (`wants()` is false while it is set, so a paint racing
   the hide is not copied, and the monitor thread drops a slot taken while paused, as for
   `closing`) and calls `host.was_hidden(1 | 0)`: CEF stops compositing a hidden off-screen
   browser altogether. The 1 Hz `preview stats` line gains ` paused {0|1}`. An active renderer
   never opens a preview, so nothing else changes. A hidden page is a hidden page to Chromium
   too: its rAF stops and its timers may be throttled (the host runtime's `Beat` is a chained
   100 ms `setTimeout`), so Health's `pages[]` row for the preview may show a larger
   `sinceLastMs` while paused. Nothing on the engine acts on the preview page's beat age (the
   K3a/standby deadlines and eligibility read the program pages; the bus drops a page only when
   its socket closes), and actions still reach the page and are answered: the host runtime handles
   them in WebSocket message handlers, not timers. The §2.14 rig tests that waited for the
   preview state `ok` with no client now connect a viewer first: without one no frame flows, by
   design.
   **Resume-paint finding:** `was_hidden(0)` alone repaints a static page. Measured with real
   CEF (test (f) below): a cued `bball-lower-third` at rest, viewer gone, preview paused (`paints`
   flat at 0 for over 2 s), viewer back → a non-black frame reached the new viewer **119 ms** after
   it connected (bound 1 s; the design asked whether it happens within 300 ms). No `invalidate`
   call was added and the structural test `preview_module_cannot_name_the_timing_path` still
   forbids `invalidate(`; the periodic forcing rejected above stays rejected.
5. **Supervisor.** It subscribes to the hub's viewer count for its channel when it has a hub
   (`Woke::PreviewViewers` on `changed()`). The target is `visible = viewers > 0` with
   hysteresis: a resume (`false → true`) is sent at once; a pause (`true → false`) only after the
   count has been 0 continuously for `PREVIEW_PAUSE_AFTER = 2 s` (tab switches and the UI's 1 s
   reconnect), checked on the 100 ms tick. A preview nobody has watched since the supervisor
   started is paused at once (nothing to hold open for), so until the first viewer's first frame
   the monitor state stays `restarting`, as at any start. `PreviewLife` gains
   `visible_sent: Option<bool>`; `Down::PreviewVisible{target}` is sent (a) right after every
   successful `OpenPreview` send and (b) whenever the target differs from `visible_sent` while
   the preview is asked. `PreviewLife::default()` (promotion, rebuild, policy off) resets it, so
   the replacement standby gets `OpenPreview` + `PreviewVisible(current)`; it is never sent to
   the active; a send error is logged at warn like `OpenPreview`'s. A pause also calls
   `Hub::clear_preview_frame`, so a viewer arriving later never sees a picture from before the
   pause. Info lines `preview paused: no viewer for 2 s` / `preview resumed: viewer connected`
   with the channel field. Health is unchanged (no new fields). Without a hub (unit tests,
   self-test) the count reads as watched.
6. **Kit (acceptance run).** `show-kit.py` `settings()` takes `SHOW_PREVIEWS=on|off|auto`
   (default `auto`, unchanged behaviour) → `ui.previewMonitors: true | false | omitted`, recorded
   in `session.json` as `previewMonitors` (`"auto"` included). `RUN-SHOW-API-PREVIEWS.command` is
   `RUN-SHOW-API.command` with `SHOW_PREVIEWS=on`, in the `PATHS` manifest (the kit copies every
   `scripts/kit/*`) and described in `SHOW.md`. The cef_authority harness writes a `settings.json`
   with `ui.previewMonitors: true` into its data dir, since D-058 would otherwise leave (e) and
   (f) without a preview.
7. **Budget check on this Mac** (§7 method; standby renderer process tree = browser process +
   CEF helpers, `cputime` delta over 10 s, RSS summed; one 1080p59.94 channel, mode A, no NDI
   runtime; release build; `scripts/dev-preview-budget.py`). The animating graphic is the cued
   `bball-stat-card` driven by an `update` every 400 ms (each ≈ 1 s of count-up and highlight),
   which also runs JS in the standby's program page, so these rows are heavier than §7's
   "animating on its own" row and are compared with each other; the §7 figure is kept for
   reference only. Agent shells coalesce timers: cost numbers, not timing.

   | Build | Scenario | Standby tree CPU | Standby tree RSS | Active tree |
   |---|---|---|---|---|
   | this branch, release | cued stat card animating, **viewer connected, 10 fps cap** (probe saw 8.2 / 8.8 monitor fps) | **8.1 % / 8.9 %** (two runs; browser process 4.4, GPU helper 2.7, preview render process 1.3) | 837–839 MB | 2.7 % / 628 MB, 3.5 % / 633 MB |
   | this branch, release | same, **no viewer (paused)** | **2.3 % / 2.8 %** | 824–830 MB | 2.3–2.6 % / 631–636 MB |
   | this branch with `PREVIEW_FRAME_RATE = 30` (temporary build, same driver) | viewer connected (probe saw 10.1 monitor fps) | 11.5 % (browser 5.7, GPU helper 3.4, preview render 1.8) | 842 MB | 3.0 % / 634 MB |
   | §7 row, 2026-12-06 (release, 30 fps, graphic animating on its own, no pause) | cued graphic animating in the preview | 6.6 % | 809 MB | 2.1 % / 643 MB |

   With a viewer the cap takes about a quarter off the preview's cost (11.5 → 8.1–8.9 %); with no
   viewer the preview costs nothing over an idle standby (2.3–2.8 %, against §7's idle 2.1–2.3 %).
   RSS is unchanged: the browser stays open, hidden. R14/R20 are judged on the M2 mini, not here.
8. **Tests.** proto: `preview_messages_round_trip_and_the_protocol_is_7` (round trip of
   `PreviewVisible` true/false, version 7, a protocol-6 renderer refused at `Hello`). Renderer:
   `preview_browser_is_10_fps_cpu_paint_without_external_begin_frames` (replaces the 30 fps
   pin), `wants()` false while paused, the structural test unchanged. `tests/monitor.rs`
   `preview_viewers_are_counted_and_a_cleared_frame_is_never_resent`: real WS clients, 0 → 1 → 2
   → 1 → 0 with a polite close and an abrupt drop, program clients not counted,
   `clear_preview_frame` empties the cell and keeps `ok`, a new client gets the state frame and no
   binary until the next publish, sequence monotonic across a clear. `channels_preview_tests.rs`
   (`fake-pages` rig; the fake renderer records and honours `PreviewVisible`):
   `preview_visible_follows_the_viewer_count_with_a_two_second_pause` (no viewer: `OpenPreview`
   then `PreviewVisible{false}`, cell empty; connect → `true` within 300 ms; disconnect → `false`
   in 2–2.5 s, state stays `ok`, cell cleared; reconnect inside 2 s sends nothing; never to the
   active), `promotion_gives_the_replacement_standby_open_preview_and_preview_visible`,
   `previews_off_sends_no_preview_visible`. Real CEF (`#[ignore]`):
   `cef_authority_preview_pauses_without_a_viewer` (f): with no viewer the standby's `sent`
   counter is flat and `paused 1` while the cued stat card is animated by updates; a viewer gets a
   frame within 1 s (125 ms) and at most 11 fps over 3 s (8.0 fps, 24 frames); the static
   lower third, viewer gone, paused, viewer back → non-black frame in 119 ms. (a)–(e) still pass.
   Kit: `test_show_previews_env_maps_to_settings_and_session`; the renderer-stats parser fixture
   carries the new `paused` field.
