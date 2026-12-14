# noPlayout: build plan

- **Status:** design draft **rev 4**, the last design round: Rayleigh checks N7–N9 against review 3's "Required
  correction" text, then the plan goes to Caleb for approval. Nothing here is built yet. Rev 1 (87908b9) got REWORK in cold
  review 1 (11 findings, 4 blocking); rev 2 (c90763d) got REWORK, converging, in cold review 2 (1 blocking N1, 5 should
  N2–N6); rev 3 (d743711) got REWORK in scoped cold review 3 (`~/OrgWork/projects/noplayout/reviews/plan-review-3.md`: 1
  blocking N7, should N8, minor N9, plus a Q1 wording fix; N2/N3/N4/N6 closed). All are answered in **§ Review 3
  disposition**, **§ Review 2 disposition** and **§ Review 1 disposition** at the end. Rev 4 changes only those items.
- **Caleb's answers are binding here:** D-015 (2026-11-26) answered Q1–Q5 as recommended, including the N1 scope of Q2
  (a third-party graphic's self-run clock is exact on the first failover only; replacement standbys and web late
  joins/reconnects lose replay-age time and are flagged). Rev 3 is written to match. Only Q6 is still open.
- **Author:** Franky (CTO). Rev 1 card t_95b8a2c9; rev 2 card t_63bf63cf; rev 3 card t_184845fe; rev 4 card t_e861eb8b,
  2026-11-26. Branch
  `design/plan` (local only), with `main` merged in at 96a24c2 (D-012…D-014) and 4e4e538 (D-015).
- **Inputs:** `IDEA.md` (source of truth), `docs/BUILD-BRIEF.md`, `docs/01-decisions.md` **D-001…D-015** (D-009 UI answers,
  D-010 research picks, D-011 OES-only decoder, D-012/D-014 Basketball package as a public Apache-2.0 fixture with OFL fonts,
  D-013 OES test corpus from `unc-virtual-score-server`, D-015 answers to Q1–Q5 are binding here), Robin's
  `2026-11-26-noplayout-foundations.md` + addendum, Robin's `2026-10-30-replayserver-ndi-license.md`, Usopp's **`UI.md` rev 3
  (final build target)** + `noplayout-mockups.pdf` (24 pages) at `~/OrgWork/projects/noplayout/design/`, cold reviews 1, 2 and 3.
- **Companion file:** `DECISIONS.md` (engineering decision record, entries E-001…E-059). Where this plan says "E-0nn", the
  reasoning is there. Rev 2 supersedes E-008, E-012 (in part) and E-019, and amends E-001, E-006, E-013, E-014, E-017,
  E-020, E-023 and E-033. Rev 3 adds E-052…E-057 and amends E-041, E-043, E-045, E-048, E-049 and E-050. Rev 4 adds E-058
  (timer declarations) and E-059 (load frontier), and amends E-052, E-053 and E-056. Old text is kept and marked.
- **D-031 revision (2026-11-30, card t_ea0c1fdb; docs only, no design change).** Caleb reordered the road to first air
  (D-031): **M0 → M1 → M2 → M4 → M5 → M6-Mac (first air)**, then **M3 → M4.5 → M6 Windows/Linux**. This revision applies
  that order and its five approved consequences to §1, §2.8, §2.10.2, §2.13.3a (new "Game clocks at first air"),
  §2.13.6, §2.14, §4.3, §6, §6.2, §7 (sections now in build order; M6 split into M6-Mac and M6 Windows/Linux per D-018),
  §8.1, §9 and Q2. Where an earlier-built milestone needed something that rev 4 placed in M3 or M4.5, the item moves
  earlier and says so. Other decisions since D-016 (D-017…D-030) still override this text where they differ; only the
  ones that define M6-Mac (D-018…D-022) are folded in here.
- **D-060 revision (2026-12-08, card t_d321f144; docs only: it records D-059/D-060 and the S1 build spec, whose
  design lands as ADRs 0171–0175 with S1's PR).** Caleb's D-059 makes
  every item field either typed or linked to a variable in noPlayout's data server, and D-060 builds its first slice now.
  M4.5 is split into four slices: **M4.5-S1** (Show variables and linked fields) is built **after M5's A0 contract freeze
  and before the rest of M5**, so M5 and M6-Mac (first air) slip by S1; **M4.5-S2** (OES, native), **M4.5-S3** (file
  sources) and **M4.5-S4** (the rest of Data sources) stay after first air. This revision applies that to §1, §2.2, §2.8,
  §2.13.3a, §2.13.6 and §7. The slices S1–S4 are not the spikes S1a…S9 (§7, "Spikes"); this plan always writes the
  slices with their `M4.5-` prefix where the two could be confused.
- **D-062 revision (2026-12-09, card t_5921f2db; docs only, no design is built).** Caleb's D-062 adds **M3-R, a tablet
  remote page**, right after M3 and before M4.5-S2 (Robin's report 2026-12-09-noplayout-web-control, option (b)). This
  revision adds its §7 section (scope, engineering positions for its ADRs, tasks, Done-when, the HTTPS option and
  Franky's size) and applies the order to §1, §2.12 (a pointer) and §7; the full UI in a browser and multi-operator
  arbitration stay out.

Every version below was checked against crates.io / npm on 2026-11-26, and the APIs this plan depends on were read in the
published crate source at exactly that version (see §3, "Verified"), except where §3 says "version-checked only". Nothing was
compiled or run yet: frame pacing, readback cost, IPC cost and **recovery time** are still design inputs. Spikes S1–S8 measure
them before anything is built on top (§7, "Spikes"); the recovery spike runs in M1, not M6.

---

## 1. Summary

noPlayout is four kinds of process on one machine (rev 2 adds the output process and the standby renderer, E-040/E-041):

1. **`noplayout-app`**: the Tauri v2 + Svelte window. It holds no show state. It starts and watches the engine and talks to it
   through the same HTTP/WebSocket API that Companion uses.
2. **`noplayout-engine`**: headless Rust. It owns the graphics library, shows and rundowns (with Take IDs), playout state,
   the on-air action journal, settings, data sources, the HTTP server (API, web outputs, graphics files) and the supervisor.
3. **`noplayout-output`**, one per channel: small, no CEF. It owns the channel's 60000/1001-style clock, reads finished
   paints from shared memory, converts pixels and sends NDI with explicit timecode. It keeps sending (holding the last good
   frame) while a renderer fails over, so NDI receivers never lose the source.
4. **`noplayout-renderer`**, **two per channel**: CEF offscreen. One is **active** (its paints go to air), the other is a
   **warm standby** that receives the same live action stream and keeps the same graphics running, painting at a low rate.
   The standby also hosts the channel's preview page. If the active renderer dies or hangs, the standby is promoted in
   about a frame or two and a new standby is started behind it.

All pages (the CEF program pages, preview, web outputs, the editor preview) run one OGraf host runtime, `ograf-host.js`,
and receive the same ordered, timestamped action stream from the engine over a WebSocket. Only the active renderer's program
page is authoritative, and only pages holding that renderer's launch token can claim the role. Recovery has an explicit
contract (§2.13). Every copy of a graphic in every page has a recorded **fidelity** (§2.13.3a): a copy that saw the graphic
live, or that was restored through a declared checkpoint, is exact, running clocks included; a copy rebuilt by replaying the
journal is exact for data, steps and action effects, but anything a third-party graphic times by itself comes back behind
by up to its replay age, and that is flagged on the On-air strip (Caleb, D-015). The ≤ 2 s same-state guarantee covers a
single failure while the standby is exact; the plan says precisely when that is (§2.13.3a).

Build order is IDEA §11's milestones plus **M4.5 Data sources** (D-008), in the order Caleb set for first air on macOS
(D-031, replacing D-018's order), as amended by D-060 and D-062: **M0 → M1 → M2 → M4 → M5 A0 (contract freeze) →
M4.5-S1 Show variables → rest of M5 → M6-Mac (first air)**, then **M3 Web outputs → M3-R Tablet remote page →
M4.5-S2…S4 Data sources (the rest of M4.5) → M6
Windows/Linux**. **Proposed, pending Caleb (D-066 (4)):** a new milestone, **M4.6 Data integration, rosters and
replication**, after M4.5-S4 and either before M6 Windows/Linux (**"M4.6 first"**, this plan's proposal) or after it
(**"M6 first"**); until Caleb picks, the approved chain above stands and M4.6 is not scheduled (§7 "Order").
The first show therefore has NDI output, Playout and Edit mode and Show variables with linked fields
(score, period and a game clock that live in the engine, not in the on-air graphic), but no web outputs and no
scoreboard feed. Its game clock is a linked Show clock variable or is run from the operator screen or the API
(§2.13.3a, "Game clocks at first air"). D-062 adds **M3-R, a tablet remote page** (status/tally, touch TAKE/NEXT/OUT
by Take ID, variable buttons and the program monitor) right after M3, ahead of M4.5-S2; until then Companion's Web
Buttons page is the touch remote.

---

## 2. Architecture as it will be built

### 2.1 Processes

```
┌ noplayout-app (Tauri v2, one per desktop session) ─────────────────────────────────────┐
│ Svelte UI · supervises engine (spawn, restart, reattach) · file dialogs · OS hotkey info │
└──────────────┬──────────────────────────────────────────────────────────────────────────┘
               │ HTTP REST + WebSocket on 127.0.0.1:<port> with the internal UI token (E-034)
┌──────────────▼ noplayout-engine (exactly one, single-instance lock) ───────────────────┐
│ library · shows/rundown · playout state machine · settings · data sources              │
│ HTTP server (axum): /api/v1 · /ograf/v1 (Server API) · /out/* · /graphics/* · /host/*  │
│ WS: /ws/events · /ws/host/<ch> · /ws/monitor/<ch>/<src> · supervisor/watchdog · journal │
└──────┬───────────────────────────────┬──────────────────────────────┬──────────────────┘
       │ control socket               │ control socket ×2             │ HTTP + WS (host
       │ (one per channel)            │ (active, standby)             │ protocol), loopback
┌──────▼ noplayout-output --channel <id> ─┐   ┌──────▼ noplayout-renderer --channel <id> --slot a|b ───┐
│ channel clock (pacing authority)        │   │ CEF browser process (own root_cache_path per slot)    │
│ shm reader: newest READY paint ◄────────┼───┤ program browser: writes paints into its shm ring      │
│ convert (unpremul / key) → pair snapshot│   │   (active: every slot; standby: every 6th slot)        │
│ sender threads: FILL, KEY (or F+A)      │   │ preview browser (standby slot only): 30 fps max        │
│ sender-progress monitor · oracle tap    │   │ preview monitor tap → JPEG → engine                    │
│ program monitor tap → JPEG → engine     │   │ CEF helper subprocesses = the same executable          │
│ replica-divergence check (a vs b)       │   └────────────────────────────────────────────────────────┘
└─────────────────────────────────────────┘     two per channel: one ACTIVE, one WARM STANDBY (E-041)
External: OBS/vMix/CasparCG browser sources → /out/*; Companion/Stream Deck → /api/v1, /ograf/v1 and the RossTalk-compatible
listener on 7788 (off by default, D-010); NDI receivers ← output-process senders; scoreboards → engine data-source transports.
```

**Why rev 2 splits output from rendering (E-040, E-041; review 1 F1/F2).** In rev 1 the NDI senders lived in the renderer,
so a renderer death removed the NDI sources, receivers had to rediscover them, and a fresh CEF had to rebuild the graphics'
state from a log that could not hold all of it. Now:
- the **output process** (no CEF, small) owns the channel clock and the NDI senders. It survives any renderer failure and keeps
  sending the last good frame with fresh timecode, so receivers never lose the source;
- two **renderer processes** per channel run the same program page and receive the same live action stream. The active one
  feeds air; the standby paints at a sixth of the rate and is promoted in one or two frames when the active one fails. A
  standby that has executed an instance's actions itself, in real time, holds state no log can rebuild (a graphic's own
  running clock, counters changed by custom actions). After promotion a new standby is started behind it; that replacement
  has *replayed* the instances already on air, which limits what the next failover can restore (§2.13.3a, D-015).
- Full-rate pixels now cross one process boundary, through shared memory written in the `on_paint` copy that rev 1 already
  had to make (E-042), so there is no extra copy.

Why the engine is its own process (E-001): a UI crash or a webview hang never drops air, the engine can run headless on a
rack PC (controlled from Companion), and the core can be tested in CI without Tauri. The app spawns the engine if none is
running, or attaches to the running one. Quitting the app asks the engine to shut down gracefully. If the app *crashes*,
the engine keeps running and the next app launch reattaches without a prompt.

Engine death (E-033): renderers and output processes lose their control sockets. Output processes keep sending the last good
frame for a 3 s grace period, then everything exits (no orphan CEF processes). The app's supervisor restarts the engine. A
**supervised restart** restores on-air state automatically from the persisted journal (§2.13, cold path). A **cold start**
(machine or app relaunch) asks first, as IDEA §5.1 says ("Restore them?", Enter = Restore). An **app crash with the engine
still running** is neither: the app reattaches and nothing is replayed (the engine never stopped).
Failure condition for this design: engine restart to first restored NDI frame > 5 s (measured in M6; R17).

### 2.2 Workspace layout (E-002)

```
noPlayout/
├─ Cargo.toml                 workspace; [workspace.dependencies] carries every pin in §3
├─ rust-toolchain.toml        1.100.0, edition 2024 (E-029)
├─ deny.toml                  cargo-deny licence + advisory gate (E-032)
├─ crates/
│  ├─ noplayout-core/         lib + [[bin]] noplayout-engine (D-001 name kept for the library)
│  ├─ noplayout-renderer/     bin: CEF host; writes paints to shared memory; never sends NDI (D-001)
│  ├─ noplayout-output/       bin: channel clock, shm reader, conversion, NDI senders, oracle tap (E-040)
│  ├─ noplayout-app/          bin: Tauri v2 shell (D-001)
│  ├─ noplayout-proto/        lib: IPC + host-WS message types, versioned; no heavy deps
│  ├─ noplayout-frames/       lib: the shared-memory paint ring protocol (E-042), used by renderer and output
│  ├─ noplayout-ndi/          lib: NdiOutput/NdiReceiver traits + grafton-ndi impl, runtime detection
│  ├─ noplayout-pixels/       lib: unpremultiply, key, shaped/unshaped fill, monitor scale + JPEG, test pattern math
│  ├─ noplayout-oracle/       lib (test + harness only): decodes the frame-oracle and recovery-probe patches from pixels
│  ├─ noplayout-datasource/   lib + [[bin]] noplayout-capture: transports, framework, capture/replay format
│  ├─ noplayout-decoder-oes/  lib: the OES decoder plug-in (one crate per decoder, E-022)
│  └─ xtask/                  cargo xtask: fetch CEF, dev-bundle the renderer (macOS), run, package, preflight (§8.2)
├─ web/
│  ├─ host/                   TypeScript: ograf-host.js, renderer.html, out pages (program/fill/key/preview)
│  └─ ui/                     Svelte 5 app for Tauri
├─ third_party/ograf/         EBU OGraf v1 schemas + examples vendored at 945f8bb (MIT, LICENSE kept)
├─ fixtures/                  our own test graphics (alpha ramp, frame-oracle, recovery-probe, test pattern, designed/*) +
│                             goldens; basketball-ograf-package/ (Caleb's, Apache-2.0, Barlow fonts OFL; D-014)
├─ docs/  (adr/, test-shows/, how-to)   STATUS.md   README.md   LICENSE (Apache-2.0, D-010)   NOTICE
```

`noplayout-renderer` must not depend on `noplayout-core`: it only links `proto`, `frames` and `cef` (plus `pixels` for the
preview JPEG). `noplayout-output` links `proto`, `frames`, `ndi` and `pixels`, and never CEF. That keeps the CEF build graph
small, keeps show logic out of both, and lets the output process start in well under a second.

### 2.3 Engine internals (`noplayout-core`)

| Module | Owns | Notes |
|---|---|---|
| `library` | import (folder/zip), validation, storage, serving | Validates the manifest against the vendored v1 schema (jsonschema, offline, E-024). Rejects `supportsRealTime: false` (v1 non-goal). Zip import uses `ZipFile::enclosed_name` (no path escape), size caps. Each package version is stored content-addressed: `library/<graphic-id>/<sha256-12>/`, served at `/graphics/<id>/<hash>/…`, so `main` and assets resolve relative to the manifest and a re-imported version never changes an on-air instance. Classification Coded / Designed. |
| `show` | shows, groups, rundown items, Take IDs, item data, per-item data-source mappings | §2.6. Autosave debounced 500 ms, atomic. |
| `playout` | per-channel layer stack, instances (with generation), cue/take/next/out/clear, the on-air journal, revisions, result commit | The single state authority. Every change bumps the channel revision and emits an event. §2.7, §2.13, §2.14. |
| `hostbus` | the host WebSocket: registration and authority (§2.14), ordered timestamped actions to every page of a channel, snapshot/live handoff, result collection | §4.3. |
| `outputs` | output config per channel (web, NDI), NDI name rules, runtime presence, status lights | Builds the output-process `Configure` message. Abstract `OutputKind` so DeckLink can be added later (IDEA §8). |
| `supervisor` | spawning output processes and renderers (active + standby), incarnations and launch tokens, failure detection per kind, promotion, standby rebuild, channel restart on format/NDI-mode change | §2.13, §4.2. |
| `api` | `/api/v1` (noPlayout), `/ograf/v1` (Server API), `/ws/events`, OpenAPI at `/api/docs` | §2.9. |
| `settings` | versioned JSON, validation, prepare/commit/rollback apply transaction, effective revision, last-good, migrations | §2.11. |
| `datasource` (wraps the crate) | running sources, the variable store (formerly "field store"; D-059), links to items, overrides, health | §2.8. The store's logic is in the `noplayout-datasource` crate; from M4.5-S1 the Playout actor owns the store at runtime, so variable ops, links and TAKE are ordered by one actor (ADR 0171). |
| `health` | counters from renderers and sources, event log (ring of 500), Copy diagnostics | |
| `rosstalk` | RossTalk-compatible TCP 7788 listener, off by default (D-010) | §2.9.3. |

Runtime: tokio multi-thread. The playout state lives behind one actor task per channel (an mpsc command queue), so actions
on a channel are totally ordered without locks across awaits.

### 2.4 Renderer internals (`noplayout-renderer`)

Two per channel, `--slot a` and `--slot b`. Which one is **active** is the engine's decision (§2.13); the process only knows
its current role from the last `Role{active|standby}` message. Threads:

| Thread | Does | Real-time? |
|---|---|---|
| main / CEF UI | `cef::execute_process` first (helper subprocesses exit here), then `cef::initialize`; message loop. macOS: `external_message_pump` + `do_message_loop_work` driven by `on_schedule_message_pump_work`. Win/Linux: CEF's own loop (`run_message_loop`). Receives `on_paint`. | no |
| begin-frame (mode A only) | computes the same `T_k` as the output process from the channel epoch it was given (§5.1) and posts `send_external_begin_frame` to the UI thread at `T_k − lead`: every slot when active, every 6th slot when standby | yes (elevated priority) |
| ipc | control socket (heartbeat, configure, role, health, events) | no |
| preview monitor (standby only) | downscale the preview browser's paints to 480×270, JPEG, send with credits | no |

CEF settings: `windowless_rendering_enabled = 1`; browser `background_color = 0x00000000` (fully transparent: CEF allows only
0x00 or 0xFF alpha); program browser `external_begin_frame_enabled = 1` in mode A, otherwise `windowless_frame_rate =
ceil(fps)` when active and `10` when standby (`set_windowless_frame_rate` switches it at promotion); preview browser (standby
slot only) `windowless_frame_rate = 30`; `shared_texture_enabled = 0` (CPU `on_paint`, E-005); `root_cache_path` = absolute
per-channel, **per-slot** dir (CEF's process-singleton lock forbids sharing); audio muted (`set_audio_muted`; audio is a v1
non-goal). `on_render_process_terminated` → `Event::PageTerminated` to the engine at once (failure kind K2, §2.13);
`on_console_message` → forwarded and counted (conformance tests assert zero errors).

`on_paint` copies CEF's BGRA buffer (premultiplied, upper-left origin; only valid inside the callback, so the copy is
mandatory, one `memcpy` of 8.29 MB at 1080p) **straight into a free slot of this renderer's shared-memory paint ring** (E-042)
and publishes it with its **paint identity**: `{renderer_incarnation, paint_seq, painted_at_mono_ns}`. `paint_seq` counts
`on_paint` calls; it is **not** tied to any begin-frame or output slot, because `on_paint` carries no begin-frame id and CEF
may coalesce or drop begin-frames (#4311). The output slot `k` is assigned later by the output process (§5.3).

**Paint probe (E-057; review 2 N6).** A static scene legitimately produces no `on_paint` (no damage), so "no new paint" alone
cannot tell a static graphic from a stalled compositor, and a live rAF counter does not prove pixels needed repainting.
The renderer therefore forces the question: whenever its program browser has delivered no paint for **100 ms**, the begin-frame
thread (mode A) or ipc thread (mode B) posts `BrowserHost::invalidate(PaintElementType::default())` (the view; present in
the cef 156.7.0 bindings for every target we build, `ImplBrowserHost::invalidate`) to the CEF UI thread, and writes
`{probe_seq, probe_requested_mono_ns}` into its ring's control header (§5.3). CEF answers an invalidate with a full-view
`on_paint` whatever the scene's damage, so a healthy static scene answers every probe within a frame or two; a stalled GPU
or compositor answers none, whether rAF is advancing or stopped. The output process, not the renderer, judges the answer
(§2.13.1 K2g), so a renderer that lies about itself is still caught. Cost: on a fully static scene, one full-view repaint and
ring copy every 100 ms (≈ 83 MB/s at 1080p, well under the moving-scene rate R2 already budgets). Whether `invalidate`
produces a paint under `external_begin_frame_enabled` on each OS is an S7a check (mode A posts the next begin-frame as usual).

### 2.4a Output process internals (`noplayout-output`, one per channel; E-040)

| Thread | Does | Real-time? |
|---|---|---|
| pacer | owns the channel clock (§5); at each deadline `T_k` claims the newest complete paint from the **active** renderer's ring, converts it once into an immutable pair snapshot (FILL+KEY, or Fill+Alpha), stamps `tc(k)` and hands it to each sender thread's one-deep queue (newest wins); checks the active ring's paint-probe header every slot (K2g, §2.13.1) | yes (elevated) |
| sender ×1 or ×2 | one thread per plane, each owning one `FrameSink` (`NdiSink` from M2; `DumpSink` in M1 and in CI, which writes the frame, `k` and `tc(k)` to disk through the same thread and queue): `submit` of the snapshot for its plane; records `submit_started/returned_mono` and the last `k` submitted (§5.4) | yes |
| progress monitor | 10 Hz: per-sender submit age, pacer lateness, ring health of both renderers; raises `SenderStall` (slow), `SenderStuck` (non-returning, §5.4), `PacerLate`, `ProducerStale` | no |
| monitor | program monitor tap (what actually went to air): every *n*-th snapshot → 480×270, checkerboard, JPEG → engine with credits | no |
| divergence | every 6th slot, compares 64×36 luma thumbnails of the active and standby paints for the same slot (mode A) or for the nearest paints (mode B); persistent difference → `ReplicaDiverged` (§2.13.4). Evidence of difference only; never evidence of equal state (§2.13.3a) | no |
| ipc | control socket to the engine: `Configure`, `Activate{renderer_incarnation}`, `TestPattern`, `Shutdown`, `Ping`; up: `Hello{epoch}`, `Pong`, `Health`, `Event` | no |

While no fresh paint is available from the active renderer (failover in progress, or a static graphic), the pacer **holds**:
it resends the last converted snapshot with the new `tc(k)`. NDI receivers therefore never see the source disappear during a
renderer failure; they see the last good frame held. Held slots during a failover are counted separately (`held_failover`)
from ordinary repeats.

### 2.5 OGraf host runtime (one runtime, five roles)

`web/host` builds `ograf-host.js` + `renderer.html`, served by the engine at `/host/`. Roles: `program` (CEF program browser of
the active **or** standby renderer; only the active one's results are authoritative, §2.14), `preview` (CEF preview browser
and `/out/<ch>/preview`), `web-program`, `web-fill`, `web-key` (browser sources), `editor` (Edit mode preview). The role
changes only presentation (§2.10.2) and whether results can be authoritative; it never grants authority by itself (§2.14).

The runtime:
- keeps one container element per layer (z-order = layer number) plus hidden **cue slots**;
- creates the graphic element from the manifest's `main` (dynamic `import()` of the package URL), calls
  `load({data, renderType: "realtime", renderCharacteristics: {resolution, frameRate: 59.94006…}})` and **never sends
  another action to that instance before `load` resolves** (OGraf O5); actions that arrive meanwhile queue behind it;
- calls methods in the order the engine sequenced them and does not await one before starting the next (O8);
- merges partial `updateAction` data locally for its own snapshot; treats `currentStep: undefined` as "at end" (O7);
  supports `stepCount: -1` (NEXT STEP keeps sending `delta: 1` until the graphic reports the end, O6);
- passes `skipAnimation` through on every action type;
- reports each result (`statusCode`, `statusMessage`, `currentStep`, any extra payload) with the action's `seq` and
  `instanceId`/`generation`, in whatever order the graphic's promises resolve (the engine orders them, §2.14);
- times out a `load` after 10 s and any other action after 5 s, reporting the timeout as an error (never wedges the layer);
- for graphics that declare `v_noplayout` checkpoints, takes them only at a quiescent cut and restores them with the timed
  journal tail (§2.13.4, E-056); it never delays an on-air action to take one;
- sends a **liveness beat** every 100 ms from a `setTimeout` loop on the page's main thread (`Beat{n, rafCount}`), so a
  JS main-thread hang is visible within a few hundred ms (§2.13.1, kind K3). `rafCount` is **diagnostic only** (Health
  shows "animation frames stopped" if it stalls while beats continue); it is not a compositor-health signal. Paint health
  is judged by the paint probe (§2.4, E-057);
- in test builds only, draws the frame-oracle overlay (§5.5) when a test asks for it. It is off in release builds and
  invisible to graphics.

TypeScript types come from npm `ograf` 1.2.1 (matches the pinned spec commit). Unit tests (vitest) run the runtime against
fake graphics that misbehave on purpose (slow load, throwing actions, overlapping calls).

### 2.6 Data model

All files are JSON with `schemaVersion` and are written atomically (§2.11). Ids are UUIDv7 strings, except channel ids,
which are slot strings `"1"`…`"4"` (ADR 0108: OGraf `rendererId`, RossTalk framebuffer n = channel n + 1).

```text
Settings (per computer) { schemaVersion, server {port=8686, scope: anyone|lan|localhost, accessToken?}, channels[1..=4] {
  id, name, format {width, height, rateNum, rateDen}, layers=10,
  web {enabled}, ndi {enabled, sourceName, mode: fillAlpha|separate, fillType: shaped|unshaped (default per mode, E-009)} },
  hotkeys{…}, ui{clock24h, uiScale}, rosstalk{enabled=false, port=7788},
  sourceConnections{ <show source key> → Transport {serial|tcpDial|tcpListen|udp, port/host/…} } }   (D-009)

Show { schemaVersion, id, name, groups[] {id, name, collapsed}, items[] RundownItem,
  dataSources[] {key, name, decoderId, layout}   (what the show expects; no ports or hosts, D-009),
  takeIdKeys[] {key, takeId, action: cue|cueAndTake}, onAir (written by the engine, used by restore) }

RundownItem { id, takeId: u16 (1..=9999, unique in show), name, groupId?, graphic {id, versionHash},
  data (JSON object), target {channelId, layer}, liveUpdate=true,
  mappings[] {field, from: {sourceKey, sourceField} | manual, format?, overridden: bool, overrideValue?} }
```

**Take IDs (D-005, D-010, E-021):** a `u16` per item, unique within the show (enforced by the engine, not just the UI: an
API request that would create a duplicate gets 409 with the clashing item named, and the UI shows the same text inline on the
field). Assignment rules are Usopp's §2.7 (auto-increment: next free after the item above; never copied on duplicate;
renumber with undo; paste remaps with a report). The engine keeps a
`takeId → itemId` index rebuilt on every rundown change. Take IDs are per show, not per channel.

### 2.7 Playout semantics

Channel state: `layers[1..=L]` each with at most one `Instance {id, generation, itemId?, graphic, data, step: Option<i32>,
phase: loading|loaded|playing|stopping|ended, journal}` plus `cued: Option<CueSlot>` and `revision: u64`. `generation` is a
per-channel counter bumped on every load into any layer or cue slot, so `(instanceId, generation)` names one occupancy
exactly, even after a layer is reused.

| Operation | What the engine does |
|---|---|
| **Select / cue** (UI select, Take ID + Enter, `cue` API, RossTalk CUE/FOCUS/UPNEXT) | Sets the channel's cued item. The preview page loads it alone (D-007). The program page **preloads** it into a hidden cue slot with `load(data)`, so TAKE is immediate (XPression "CUE = no frame delay", E-015). Recueing a different item disposes the previous preload. |
| **TAKE** | If the target layer holds an instance: `dispose` it (cut, as an XPression take replaces). Move the preloaded instance into the layer (CSS visibility flip, no DOM move), send `updateAction(skipAnimation)` first if the item's data changed since the preload, then `playAction({})` (first call goes to step 0). If no preload is ready, load then play. |
| **NEXT STEP** | `playAction({delta: 1})` on the target instance (the selected item if on air, else the most recently taken one still on air; Usopp §2.3). Disabled at the last step, but never for `stepCount: -1`. |
| **Take & advance** (XPression NEXT) | TAKE, then cue the next rundown item. Off as a default hotkey (D-007: auto-advance off); exposed in the API and RossTalk. |
| **OUT** | `stopAction({})`, then `dispose` once it resolves (or after 5 s). The only animated exit. |
| **CLEAR LAYER / CLEAR ALL** | `stopAction({skipAnimation: true})` + `dispose` at once. Always cut (D-007). |
| **Data edit on air** | `updateAction({data: <changed keys only>})`, debounced 150 ms while typing; held as pending when Live update is off. |
| **Custom action** | `customAction({id, payload})`; `id` validated against the manifest, payload against that action's schema. |

Ordering: each channel actor assigns a sequence number `seq` and a server timestamp `ts` (§4.3) to every action and appends it
to the instance's journal before sending it. The hostbus sends actions in `seq` order to every connected page. The rules for
results, authority, snapshots and incarnations are in §2.14. If no renderer is active (both failed at once), mutating API
calls still change engine state and the journal, and answer `202` with `"renderer": "restarting"`; reads answer from engine
state.

**Recovery** (what is restored after a renderer, page or engine failure, how fast, and what cannot be restored) is specified
in §2.13. Rev 1's capped log with `goto` fallback (E-019) is withdrawn: it lost real graphic state (review 1 F2).

### 2.8 Data sources and variables (D-006, D-008, D-009, D-011, D-059, D-060; E-022, E-023)

**D-059 (2026-12-08): variables, XPression-DataLinq style.** Every data field of a rundown item is either **typed** (static
data in the item, as in M4) or **linked to a variable** in noPlayout's data server. The data server is the **variable
store** below (rev 4 called it the field store). It holds variables from every source: a scoreboard decoder (OES first),
file sources, and **Show variables**, a built-in, writable source whose variables the operator creates. **Any variable
can feed any field**, through a format (below). Because a linked value lives in the store and not in the running
graphic, it changes while the graphic is off air and survives OUT → TAKE, and it is a durable input on every recovery
path (§2.13.3a). The store, Show variables, the variable API, the clock variable and linked fields are specified by
**ADRs 0171–0174** (store and Show-variable persistence · variable API and remote names · clock variable · linked fields),
which land with M4.5-S1's PR as `proposed` until Caleb approves it; where this section and those ADRs differ, the ADRs win.

Built in v1 as milestone M4.5, in four slices (D-060): **M4.5-S1** (the variable store, Show variables, the clock
variable and linked fields, with their API and UI) before first air; **M4.5-S2** (OES), **M4.5-S3** (file sources) and
**M4.5-S4** (the rest of the Data sources screens and tooling) after first air (D-031). There is **one decoder: OES**
(D-011). Every other console (Daktronics All Sport 5000 first, per D-010) is a later, self-contained plug-in change.
Prior art, used for protocol knowledge only:
Caleb's `unc-virtual-score-server` (MIT; `website/protocol.py` OES framing and field decoding, `website/ingestion.py`
serial/TCP/UDP readers including a Lantronix-style serial-to-UDP bridge, and its lesson on per-sender UDP framing) and, for
later, `daktronics-allsport-5000` 0.5.0 (MIT). No product naming, venue names, addresses or captures from either go into
noPlayout.
**D-066 (2026-12-14): clockBurn's source layer is shared, not ported a second time.** Caleb's own clockBurn already has
a Rust OES parser checked against real controller captures (`crates/cb-clock-proto`), serial/TCP/UDP/replay transports
and a timestamped capture format (`crates/cb-clock-source`, `.cbclk`), with its protocol reference in
`docs/reference/oes-protocol.md` (clockBurn origin/main ab12284). Caleb approved sharing that code with noPlayout under
noPlayout's Apache-2.0, knowing it becomes public open source, "for now": the shared part is the scoreboard source layer
only (transports, framing, decoders, capture/replay), the rest of clockBurn stays private, and future code can stop
being shared. How it is shared is **ADR 0182** (proposed in the D-066 plan PR); M4.5-S2 builds on it. The OES
facts below follow clockBurn's verified reference (**ADR 0181**), which corrects what rev 1 took from `protocol.py`.
clockBurn's real controller captures are the one exception to "no captures" above: Caleb's own recordings, brought in
for S2's tests under neutral names with host names and addresses removed ("Test corpus" below).

```text
Transport (bytes in)            Framer+Decoder (plug-in)          Variable store         Links (per item)
serial  ─┐                     ┌─ oes  (S2)          ─┐          <source>.<variable> →   item.field ← format
tcp-dial ─┼─ Chunk{peer,bytes,─┤  …later, one crate   ├─ Update ─ {value, changedAt, ─────  (manual override wins)
tcp-listen┤        t_mono}      │  per decoder        │          seenAt, raw}            → playout updateAction
udp      ─┤                     └─ registry, by id   ─┘                                  (coalesced ≤ 20 Hz/item)
replay   ─┘ (capture file; Advanced, labelled "Replay", tests + rehearsal)

Also into the variable store (same Update path, same links, override and health):
  file pollers   (S3: JSON, XML, CSV, XLSX; trait Poller, on a timer)
  network feed   (S3: subscribes to a publisher of {field, value, t_capture, state}, e.g. OCR on the clockBurn box; D-066)
  Show variables (S1: built-in, writable over the API: set, +N, clock ops; saved with the show)
```

- **Variables (D-059, ADR 0171):** a variable is named `<source>.<name>` in the UI (`Scoreboard.Main Clock`,
  `Show.Home score`) and keeps a stable internal id that links refer to. Store entries keep rev 4's
  `{value, changedAt, seenAt, raw}`; a clock variable also keeps its run state (below).
- **Show variables (M4.5-S1, D-060; ADRs 0171–0173):** a built-in source with no transport. The operator creates
  Number, Text, Yes/No and Clock variables (name, start value, limits, step buttons, quick values). They are **writable**
  over the API: set, +N/−N clamped to min/max, and the clock ops start, stop, set and reset, so Companion sends "+2" and
  the engine does the arithmetic (Companion holds no state; D-060 re-points its score and clock buttons to these routes).
  Routes address a variable by its **remote name**, a slug that renames don't change. They are saved **with the show,
  values included** (D-060), so an engine restart mid-game keeps the score. A **clock variable** runs on the engine's
  server clock (ADR 0047), **keeps running while the graphic is off air** (D-060), carries on across an engine restart,
  and may follow a leader clock (a shot clock that starts and stops with the game clock). Show variables are never Quiet
  or Lost.

- **Transports:** `serial` (tokio-serial 5.5.0 over serialport 4.10.1; by-name port selection; Linux uses
  `/dev/serial/by-id/...` so a replug onto another USB port still matches; the decoder supplies the preset, OES = 9600 baud
  as in Caleb's `ingestion.py`); `tcp-dial` (host:port, reconnect every 2 s, keep-alive); `tcp-listen` (port, optional
  accept-from address, one framer per connection); `udp` receive (port, interface, optional multicast group and accept-from
  address). UDP covers serial-to-network bridges that push datagrams (the Lantronix case): a datagram is not a frame
  boundary, so bytes go through the same framer as serial. UDP can be Quiet but never Lost (there is no connection).
  **Shared source layer (D-066 (2), home per ADR 0182):** these transports come from the shared source layer, not a
  new tokio-serial
  implementation: clockBurn's model is one blocking I/O thread per source that stamps each `read()`/`recv_from()` with
  a monotonic clock where the bytes arrive (ADR 0182 makes that the consumer's own clock), then hands bytes to the
  framer; noPlayout bridges that thread
  into its async runtime with a channel. The behaviours above (by-name serial, reconnect/backoff, per-sender UDP, reaping)
  are requirements on the shared code, and S2 adds whatever it lacks (at ab12284: `tcp-listen`, UDP multicast and the
  accept-from filter).
- **Per-peer framing state** (Caleb's lesson): one framer instance per TCP connection and per UDP sender address, never
  shared. Idle UDP peers are reaped after 300 s. Test: two interleaved senders with frames split across datagrams must decode
  both streams exactly (a shared parser splices bytes between devices).
- **Decoder plug-in contract (E-022):** a decoder is its own crate (`noplayout-decoder-<id>`) implementing `trait Decoder`:
  `id()`, `display_name()`, `serial_preset()`, `layouts()` (e.g. sport), `fields(layout) -> Vec<FieldDef {id, name, kind}>`,
  `feed(&mut self, &[u8]) -> Vec<DecodedUpdate>` (framing included, so each decoder owns its byte protocol), `stats()`. The
  registry is a static list in `noplayout-datasource` behind one cargo feature per decoder. Adding a decoder touches only:
  the new crate, one registry line, one feature line, its captures/goldens, its docs page and STATUS.md. No change to
  transports, the variable store, links, the API or the UI (they all work from `fields()`). A shared conformance test runs
  every registered decoder against its own captures, so a new decoder cannot be listed without one. Decoders run inside
  `catch_unwind`; a panicking decoder marks its source DecodeErrors and never takes the engine down.
  **D-066 / ADR 0182:** `feed` also takes the chunk's arrival time (`feed(&mut self, &[u8], t_arrival_ns)`), so a
  field's capture time is the arrival of its frame's last byte, as in clockBurn. `noplayout-decoder-oes` becomes a thin
  adapter over the shared OES decoder: the shared crate frames, checks the checksum and decodes; the adapter maps its
  field-oriented output to `DecodedUpdate`s and declares `fields()`. The registry, the feature line and the conformance
  test are unchanged.
- **States:** Off, Waiting (connected, nothing yet), Receiving, Quiet (no data for N s, default 5), Lost (port gone, TCP
  closed/refused, bind error), DecodeErrors (receiving but >0 undecodable in the last minute), Paused. Usopp §5.3 wording.
- **Links ("mapping") and override (ADR 0174 for S1):** any variable may feed any field, and one variable may feed many
  item fields; an item field has at most one link (`links: {fieldKey: {variableId, format}}` on the item). **One function
  computes an item's effective data** (typed data overlaid with resolved links) and is the only home for that rule: TAKE
  and cue load it, on-air updates send it, and restore uses it. Off air nothing is sent; the next TAKE loads the current
  values. "Send only on change" on by default (scoreboards repeat every message). **Feed variables (S2 on):** typing into
  a linked field sets `overridden` and keeps it until "Back to live" (Usopp Δ16); the engine never overwrites an
  overridden field from a source message. **Show variables (S1):** typing into a linked field sets the variable itself,
  through the format's inverse, so every field linked to it changes (UI rev 5, Caleb's Q2 (a)); there is no MANUAL state
  to clear. **Unlink** keeps the current value as typed data. S1 links top-level scalar schema fields only.
- **Source switching and fallback (M4.5-S4, D-066):** S4 adds a **switched variable**: one variable whose value comes
  from a chosen source variable (e.g. `Shot clock` from `Scoreboard.Shot clock` (OES) or from the OCR feed's shot clock),
  with an optional **auto-fallback** to a second source once the first has been Lost for a hold time the operator sets,
  and a forced **Manual** position that holds the value for typing. Items link to the switched variable as to any other,
  so the effective-data function, formats, the coalescer and recovery are unchanged. The choice, the fallback state and
  which source is live are store state owned by the Playout actor (D-059), saved with the show; connections stay per
  computer. Wherever the value is shown it carries a source badge saying which source is live (wording and look are
  Usopp's).
- **Formats:** rev 4's formatters were as sent, `M:SS`, `SS.t` under a minute, ordinal (1st/2nd…), upper case.
  **M4.5-S1** builds: clock → text `M:SS` with tenths under a minute, `M:SS` always, whole seconds, seconds with tenths;
  clock → number whole seconds, tenths; number → text as is, ordinal, upper case; number → number identity (clamped to
  the field's schema limits); text → text identity, upper case; text → choice by label or value; yes/no → boolean.
  Incompatible pairs are refused with UI rev 5's reason. **M4.5-S2** adds **to number** (OES scores arrive as
  space-padded text; the scorebug's `homeScore` is an integer) and the **value map** (`visitor` → `away`, bonus
  true/false → `bonus`/`none`); M4.5-S3 reuses both for file sources.
- **Rate:** updates to one item are coalesced to at most one `updateAction` per 50 ms (clock tenths still look continuous);
  the coalescer never delays a value by more than 50 ms. A running clock variable linked to an on-air item is pushed at
  each **display-unit boundary** computed from its anchor (once a second for `M:SS`, 10 Hz under a minute with tenths),
  through the same path and the same coalescer (ADR 0173).
- **Source quiet or lost (D-009):** every field linked to a feed variable, the game clock included, **holds its last
  value**, and the source's light goes amber "source lost" (UI.md wording). No local free-running clock for a feed:
  OES sends only the displayed value, so an OES clock is a feed variable, not a running clock. When data returns,
  fields update on the next message. Show variables cannot be lost.
- **Capture and replay:** captures record raw chunks with monotonic timestamps and peer ids. The replay transport plays one
  back at real speed or as fast as possible, through the real framer. Captures are how decoders are tested (E-023), and
  they let an operator rehearse a show without the console. **D-066 / ADR 0182:** rev 4's planned `.npcap` format is
  dropped in favour of clockBurn's existing **`.cbclk` v1** (magic `CBCLK\0\0\x01`, a JSON header, then
  `{t_ns u64, sender u16, len u32, bytes}` records per `read()`/`recv_from()`, and a trailer naming UDP senders), so every
  capture either product records replays in both. Its header and trailer can carry a host name and addresses, so the
  shared recorder gains a redaction step, and committed fixtures are always redacted (AGENTS.md: no addresses or host names
  in tracked files). The capture CLI is `noplayout-capture` (S4).
- **Storage (D-009, D-060):** the show stores what it expects (`dataSources[] {key, name, decoderId, layout}`), every
  item's links, and its **Show variables with their current values** (a running clock as its anchor, never per tick;
  show schema version bumped with a migration, ADR 0171). The connection (serial port, host, port, interface, and a file
  source's path) is stored **per computer** in that machine's settings,
  keyed by the show's source key. Opening a show on a computer with no connection for a source shows it as "Not set up on
  this computer" with the Add dialog prefilled with the decoder; a saved serial port that isn't present shows "Port not
  found" with a picker. Links survive either way.

**OES in v1 (D-011, E-023; corrected by D-066 and ADR 0181).** Rev 1 said OES "has no checksum", from
`protocol.py`, which never checks one. That was wrong. clockBurn's reference (`docs/reference/oes-protocol.md` §0–§2,
clockBurn ab12284) and its parser (`crates/cb-clock-proto/src/oes.rs`) establish, from real controller output:

- **Frame:** `STX (0x02) · type · data (fixed offsets, bytes 0x20..0xFF) · Outputs · Checksum · CR (0x0D)`. Sport is
  the exact `(type, total length)` pair: `'t'` 23 basketball, 52 baseball, 75 softball, 45 ice hockey, 117 baseball
  long; `'f'` 25 football; `'v'` 45 volleyball; `'l'` 47 lacrosse, 51 field hockey; `'w'` 49 wrestling; `'s'` 32
  soccer (any other `'s'` length is the stats packet and is dropped). Anything else is an unknown frame, counted.
- **Checksum:** `s = sum(frame[STX..=Outputs]) & 0x7F`, plus `0x20` if `s < 0x20`; it must equal the byte before CR.
  It matched all 52,387 captured baseball frames and the real football frame (1,901 of them need the `+0x20` branch;
  excluding STX matches none), and all 1,196 frames of the live field-hockey capture. Bad-checksum frames are dropped
  and counted (DecodeErrors). The 7-bit sum is **blind to bit 7** and to byte swaps, so bit-7 flags have no link
  protection: a value derived from one (below) is debounced across frames.
- **Outputs** byte is `0x30 | bits`; `0x38` in every captured frame, meaning unknown. **Digits** are ASCII, `0x3A` is a
  blank (suppressed zero); bit 7 on both digits of a score marks ≥ 100, but on a clock field it is a flag.
- **Game clock** `[2..5]`: `MM:SS`, or `SS.t` under a minute when `[5]` is blank (tenths mode: code only, never yet
  captured). **Bit 7 of `[2]` is the clock-stop bit: set = stopped, clear = running**, settled on the live field-hockey
  capture (2026-09-20); bits 7 of `[3]`/`[4]` (colon bits) stayed set through run and stop in that capture and are not
  an indicator. The decoder exposes a debounced
  `Clock running` yes/no field from it; the clock stays a feed variable (D-009), never a local free-running clock.
- **Cadence:** a continuous 10 frames/s stream (measured over TCP: p50 100.1 ms, p99 104 ms), running or stopped.
  Serial: 9600 baud **8N1** (8 data bits are required: data uses bit 7).

It runs over serial, TCP (dial and listen) and UDP. **Field coverage gap:** clockBurn decodes only the clock fields
(`ClockState`: game clock, play/shot clock, period, running, raw flags). noPlayout needs **every field** of every
layout (scores, fouls, timeouts, bonus, possession, down/distance/ball-on, innings and line score, wrestling timers,
penalties…). S2 adds those to the shared decoder, from `protocol.py`'s field offsets (prior art, D-013) checked against
clockBurn's per-sport maps (§2 of its reference) and the real captures; where they disagree the real capture decides,
and the disagreement is listed in `fixtures/oes/README.md`.

**Where the Python simulator differs** (`unc-virtual-score-server` `simulators/`, ported byte-identical into
`fixtures/oes/reference/` in M0, and the M0 vectors generated from it): it writes **no Outputs byte and no checksum**
(`build_packet` is STX + type + data + CR); it builds football at 24 bytes (real: 25), volleyball 42 (45), wrestling 42
(49) and soccer 28 (32); its `encode_clock` sets bit 7 of `[2]` on every frame, so every simulated clock reads
**stopped** under the verified rule; it streams once a second (real: 10/s); and its "Hockey" is field hockey (no ice
hockey). A checksum-checking decoder therefore rejects almost every M0 vector as it stands. Counted 2026-12-14 over
`fixtures/oes/vectors/*.jsonl` with clockBurn's layout table and checksum rule, keeping three counts apart:
- **Checksum-valid: 19** of 2,160, by coincidence of their filler byte: basketball 2, field hockey 8, lacrosse 1,
  softball 3 and **volleyball 5** (`volleyball.jsonl` lines 25, 26, 27, 172, 173).
- **Supported layout: 1,200**; the other 960 (all of football, soccer, volleyball and wrestling) have a length no real
  layout uses.
- **Accepted (checksum-valid and supported layout): 14**: the basketball, field-hockey, lacrosse and softball passes.
  The five volleyball passes are 42 bytes (real: 45), so they are not accepted.

clockBurn checks the checksum **before** the layout (`OesParser::complete`), so the parser's counters over this corpus
are **2,141 `frames_bad_checksum`, 5 `frames_unknown`, 14 `frames_ok`**, not 960 unknown: a packet of an unsupported
length is counted as bad checksum unless its checksum happens to pass.

**Test corpus (D-013, extended by D-066).** D-013's corpus stays, but it is not enough on its own: the simulators were
written from the same protocol knowledge as the decoder, so they cannot catch a shared wrong assumption (the missing
checksum is exactly such a case). S2's gate is both:
1. **Real captures** from clockBurn's `fixtures/oes/` (clockBurn ab12284): the three baseball streams (52,387 frames, recorded
   by the earlier C# tool), the real football frame (already in noPlayout's corpus as its one real datagram), and the
   timestamped 120 s field-hockey `.cbclk` with a running and stopping clock. They come over with the shared crate
   (ADR 0182's shared home), under neutral file names, with the
   `.cbclk` header's host name and address redacted (records unchanged, original MD5 kept in the README). Expected
   counts are clockBurn's (e.g. baseball `frames_ok = 52,387`, `frames_bad_checksum = 0`; field hockey 1,196 frames
   ok, none bad, `bytes_discarded = 49` because the capture starts mid-frame), plus golden field timelines for every
   field noPlayout decodes from them.
2. **The ported simulator corpus, regenerated** by `fixtures/oes/tools/gen_vectors.py` (a corrected packet builder in
   the tool; the byte-identical `reference/` files stay untouched) at the vendor lengths with an
   Outputs byte and a valid checksum and an explicit stop-bit policy (both running and stopped), and labelled synthetic.
   It covers the layouts no capture has yet (basketball, volleyball, lacrosse, wrestling, soccer, softball, ice hockey,
   tenths mode). The M0 vectors stay in place, unchanged, as a negative case with exact expected counts per file,
   asserted as separate counters under the parser's checksum-before-layout order (table below). The test lists the 19
   checksum-valid lines and asserts which 14 are accepted; it never infers one count from another.

   | File | Packets | Checksum-valid | Supported layout | Accepted (`frames_ok`) | `frames_bad_checksum` | `frames_unknown` |
   |---|---|---|---|---|---|---|
   | baseball | 240 | 0 | 240 | 0 | 240 | 0 |
   | basketball | 240 | 2 (lines 235, 240) | 240 | 2 | 238 | 0 |
   | football | 240 | 0 | 0 | 0 | 240 | 0 |
   | hockey (field hockey) | 240 | 8 (lines 50, 59, 82, 91, 123, 132, 141, 182) | 240 | 8 | 232 | 0 |
   | lacrosse | 240 | 1 (line 2) | 240 | 1 | 239 | 0 |
   | soccer | 240 | 0 | 0 | 0 | 240 | 0 |
   | softball | 240 | 3 (lines 10, 13, 40) | 240 | 3 | 237 | 0 |
   | volleyball | 240 | 5 (lines 25, 26, 27, 172, 173) | 0 | 0 | 235 | 5 |
   | wrestling | 240 | 0 | 0 | 0 | 240 | 0 |
   | **Total** | **2,160** | **19** | **1,200** | **14** | **2,141** | **5** |

   Each packet is fed as its own frame (no packet crosses `MAX_FRAME_LEN` or carries a stray STX/CR, so none is lost to
   resync). The counts depend on that check order, so reordering the shared decoder's checks is a design change: it gets
   its own ADR and a recount, never a silent edit of this table.

STATUS.md states the remaining limitation: real captures cover baseball, one football frame and field hockey only, so a
live console check is still recommended (not a gate) at the first game of each other sport.

**File sources (M4.5-S3; D-059 moves them into scope).** Rev 4 left JSON/HTTP poll and CSV/Sheets (IDEA §7, D-006) for
later. D-059 names file sources as variable sources, so the **JSON, XML, CSV and XLSX file pollers** are now in v1 as
M4.5-S3. They are not byte streams, so they are not `Decoder`s. They use the second, documented plug-in kind,
`trait Poller { fn poll(&mut self) -> Result<Vec<FieldUpdate>> }`, run by the same framework on a timer, feeding the same
variable store, links, override and health paths. M4.5-S3 ships the trait, its docs page, the in-repo test poller (a
local-file JSON poller) and the four real file pollers. HTTP JSON poll and Google Sheets are not named by D-059; they stay
deferred by D-006/D-011 unless Caleb adds them.

**Network variable feed (M4.5-S3; D-066).** A third plug-in kind beside `Decoder` and `Poller`: a source that
**subscribes** to another process publishing field updates `{field, value, t_capture, state}`. Its first publisher is
clockBurn's OCR decoder (its P7.6) on the clockBurn box, which already captures the venue camera on SDI, so OCR never
runs on the show machine (D-056/D-058 showed how little headroom the 8 GB M2 has). It is also the shape a standalone hub
would speak if one is ever built (deferred, D-066 (2)). Engineering positions the S3 ADR starts from:
- **Connection:** the noPlayout engine dials the publisher (host and port stored **per computer**, like a serial port,
  D-009) and reconnects with the same backoff as `tcp-dial`. A connection makes Lost meaningful (closed, refused);
  Quiet is no frame for the source's Quiet timeout; the publisher sends a heartbeat every 1 s when idle. Wire: one
  JSON object per line over TCP (no HTTP stack needed on the clockBurn side), versioned by a hello line that also lists
  the publisher's fields so the Add dialog can offer them, as `fields()` does for a decoder.
- **Time:** `t_capture` is in the publisher's own monotonic clock, meaningless on another machine, so every message
  also carries `t_sent` in the same clock and the engine sets the field's capture time to its local arrival minus
  `(t_sent − t_capture)`. No wall-clock sync is needed; the one-way LAN delay is left out and stated as the bound.
- **State per field:** `ok`, or `absent` (the publisher withholds a reading it does not trust; clockBurn's OCR rule is
  "right or absent"). Absent holds the field at its last value with the source's amber light, exactly as Quiet does
  (D-009); it never blanks a graphic.
- **Trust:** a publisher can put values on air, so the engine only connects out to the configured address (never
  listens for publishers), logs every connect/refusal with the address and field count, and refuses unknown field ids
  and values that do not fit the field's kind. Whether a shared token is needed on a production VLAN is the ADR's call
  (production rail 4).

**Data integration, rosters and replication (milestone M4.6; D-066 (4); ingest after M4.5-S3, completion after S4;
placement against M6 Windows/Linux proposed, pending Caleb).** Entity data (teams → players by
jersey) from any stats source, context-keyed link paths, Take-ID replication and slot-instance graphics. It reuses
S3's file reading, timers, states and parser crates rather than adding a second ingest path; §7 "M4.6" says what it adds.

### 2.9 Control API

#### 2.9.1 OGraf Server API (`/ograf/v1`, spec commit 945f8bb, OpenAPI 3.0.3, info.version 1.0.0)
- **Renderer = channel** (`rendererId` = channel id); **RenderTarget = `{ "layer": <n> }`** (a shallow object, as the spec
  requires). `GET /renderers/{id}` lists `renderTargets` as the layer range; `status` reflects the renderer's health.
- `/graphics`, `/graphics/{id}`, thumbnail, delete (refused with 409 while an instance or rundown item uses it).
- `target/graphicInstance/load|updateAction|playAction|stopAction|customActions/{id}|clear` map onto §2.7 directly, bypassing
  the rundown. Instances created this way show in the On-air strip as "API: <graphic name>".
- Errors use the spec's RFC 7807 style; a graphic-method failure answers 550 as the spec defines. Spec bug O13
  (`GET /graphics/{id}` requires `manifest` but lists `metadata`) is handled by returning both keys.
- The Server API has no upload, events or WebSocket. Those are noPlayout extensions under `/api/v1`.

#### 2.9.2 noPlayout API (`/api/v1`, documented at `/api/docs`, OpenAPI generated with utoipa 6.0.0)
Rundown: `POST /rundown/take`, `/rundown/next-step`, `/rundown/take-and-advance`, `/rundown/out`, `/rundown/clear-layer`,
`/rundown/clear-all`, `POST /rundown/items/{itemId}/cue`, `PATCH /rundown/items/{itemId}/data` (partial; respects overrides).
**Take ID routes** (D-005): `POST /takeid/{n}/cue`, `/takeid/{n}/take` (cue + take in one, for Stream Deck buttons),
`/takeid/{n}/next-step`, `/takeid/{n}/out`. Unknown Take ID → 404 `{"title":"No item 47 in this show"}`, nothing changes,
and Health logs it (Usopp §2.7). Library: `POST /library/import` (multipart zip), `GET /library`. Shows: open/save/list.
Settings: `GET /settings` (returns the document and its effective revision as `ETag`), `PUT /settings` with `If-Match:
<revision>` (validated as a whole and applied as one transaction, §2.11: `200` with the new revision, `409` if the revision is
stale, `422` with per-field errors, `500`/`503` with the failed apply step after a rollback, `503` with `degraded` if a
rollback itself failed; a `200` may carry `warnings` for failures after the commit point, §2.11 E-054). Data sources:
`GET /datasources`, `GET /datasources/{id}/values`, `POST /datasources/{id}/pause|resume`, `PUT/DELETE
/rundown/items/{itemId}/fields/{field}/override`. Health: `GET /health`, `GET /diagnostics` (the Copy diagnostics bundle,
secrets removed). Outputs: `POST /outputs/test-pattern {on}`.

`/ws/events`: JSON events with the channel revision: `tally` (per item: on air / cued, with Take ID, so Companion buttons can
light), `playout`, `health`, `datasource`, `settings`. A reconnecting client sends its last revision and gets a snapshot.

#### 2.9.3 RossTalk-compatible listener (in v1, off by default: D-010; E-037)
Off by default, under Settings → Remote control → Advanced. TCP 7788, CR/LF-terminated, case-sensitive, as XPression's.
`CUE takeid:buffer:layer`, `TAKE`, `READ`, `NEXT`, `SEQI`, `SEQO`, `LAYEROFF buffer:layer`, `CLFB`, `CLRA`, `FOCUS`, `UPNEXT`,
`GPI n` map onto Take IDs, channels (XPression framebuffer, **zero-based on the wire**: framebuffer 0 = channel 1) and
layers. `GPI n` triggers a configurable Take ID action. Unknown commands are logged, never fatal. It binds to the same
access scope as the HTTP port (§2.12). Cost: about one build card plus tests. It lets existing Carbonite CG-device presets and
the Companion XPression module drive noPlayout unchanged.

### 2.10 Outputs

#### 2.10.1 NDI (output process; E-007…E-011, E-040)
Per channel, from one rendered frame (CEF premultiplied BGRA, `P`):

| Mode / fill type | Sources | Pixels sent |
|---|---|---|
| Fill + Alpha (default), **unshaped** (default for this mode) | `NOPLAYOUT <name>` | BGRA, RGB un-premultiplied, A as rendered (NDI's documented convention: BGRA "is not pre-multiplied") |
| Fill + Alpha, shaped (Advanced, for receivers set to premultiplied) | same | BGRA = `P` unchanged |
| Separate Fill & Key, **shaped** (default for this mode, D-010; bench-confirmed on Caleb's switcher in M2) | `… FILL`, `… KEY` | FILL: BGRX, RGB = `P`.rgb (= composited over black); KEY: BGRX, R=G=B=A |
| Separate Fill & Key, unshaped | same | FILL: BGRX, RGB un-premultiplied; KEY as above |

- Never UYVA (OBS DistroAV drops its alpha plane). BGRA also skips our own RGB→YUV step.
- Un-premultiply: `c' = min(255, round(c·255/a))` for `a > 0`, RGB = 0 at `a = 0`, via a 64 KiB `[a][c]` lookup table, split
  over 2 worker threads per channel if one is too slow (S2 measures it; budget ≤ 3 ms per 1080p frame). KEY is a byte shuffle.
- Senders: `SenderOptions::new(name).clock_video(false)`; owned `VideoFrame`s submitted with `submit_video` (async, the
  displaced frame comes back for reuse; a borrowed builder is never passed to the owned submit, per review 1's API audit), `frame_rate(FrameRate::new(num,
  den))` (returns `Result`, checked once at configure); `timecode(Timecode::from_ticks(tc(k)))`, the same value on FILL and
  KEY; per-frame metadata XML `<noplayout k="…" inc="…" paint="…"/>` for diagnostics. **Acceptance tests never trust this
  metadata**; they decode the pixels (§5.5).
- `submit_video` can block under SDK backpressure even with clocking off (grafton-ndi 3.0.0 docs; review 1 F7), so each
  sender has its own thread and the pacer never calls it (§5.4).
- `connection_count()` (returns `Result<u32>`) polled at 1 Hz per sender → receiver counts and the amber "waiting" light.
- Runtime missing: `Ndi::new()` returns an error that lists every path tried. The output process reports `NdiRuntimeMissing`,
  NDI outputs go red with "NDI Runtime not installed" and the OS-specific install link (Windows `ndi.link/NDIRedistV6`, macOS
  `ndi.link/NDIRedistV6Apple`, Linux: ndi.video SDK download, since the header's Linux redist URL is empty), web outputs keep
  running, and nothing crashes. "Check again" re-runs detection without a restart.
- Branding duties (Robin 2026-10-30, Usopp §0.5): "NDI®" on first use per screen, an `ndi.video` link beside every NDI
  selector, "NDI® is a registered trademark of Vizrt NDI AB" in About, no NDI Tools redistribution, no "NDI" in the product
  name. These are M2/M4 acceptance items, not polish.

#### 2.10.2 Web outputs (M3, after first air per D-031; E-016)
`/out/<ch>/program|fill|key|preview` are role pages of the same host runtime, subscribed to `/ws/host/<ch>`. Until M3
lands, no web output exists and none is offered: the wizard, Settings → Outputs and Health show NDI only (no fake
features, §7).
- `program`: transparent background (OBS/vMix pick up the alpha).
- `fill`: an opaque page. **Shaped** = content composited over black. **Unshaped** = SVG `feColorMatrix` on the layer root
  with `color-interpolation-filters="sRGB"`, matrix keeping RGB and forcing A = 1 (filter primitives work on un-premultiplied
  values, so this outputs straight RGB).
- `key`: the same filter with R = G = B = A and A = 1, over black: the matte with linear alpha as grey levels, from the same
  scene (no separate graphic, IDEA §4.2).
- The access options (anyone / LAN only / localhost only, optional `?token=`) apply to every route on the port (Usopp Δ7).
- The "browser outputs aren't frame-locked" note is shown, as IDEA requires.
- "Send test pattern" also drives every web output (the test pattern is an OGraf graphic on the host stream), and M3 tests
  it on each web role (review 1 requirement gap).
- The CEF renderer can load `/out/<ch>/key` as well, so a pixel test compares the web key against the NDI KEY frame from the
  same Chromium. Tolerance and the fallback (a WebGL pass) are in R8.

#### 2.10.3 Test pattern
A built-in OGraf graphic (`fixtures/noplayout-test-pattern`): bars, an alpha ramp (16 steps, 0–255), a moving box and the
channel name. It goes through the real pipeline (CEF → convert → NDI, and every web output), so "Send test pattern" proves
the actual path rather than a synthetic one. It takes a reserved top layer and leaves the rundown untouched.

### 2.11 Settings, persistence, recovery (IDEA §6; E-020, E-050)
- Paths from `directories` 6.0.0 (`ProjectDirs::from("", "", "noPlayout")`): `settings.json`, `settings.last-good.json`,
  `settings.pending.json` (only during an apply), `rejected/`, `shows/`, `library/`, `logs/`, `cef-cache/<channel>-<slot>/`,
  `backups/`.
- Atomic write (`atomic_write(path, bytes)`): temp file in the same directory → write → `fsync` → rename over → `fsync` the
  directory (Unix); `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` on Windows.
- Validation lives in Rust (`serde` + explicit `validate()`), returns per-field errors.

**One owner, one effective revision.** A single `settings` actor owns the effective settings and an `effective_rev: u64`.
Every writer (the UI's form saves, `PUT /settings`, the wizard, a Take-ID-key edit) goes through it with the revision it read
(`If-Match`); a stale revision gets `409` and the caller re-reads. Writes are therefore serialized and no write is lost
silently.

**Apply transaction** (E-050). For a candidate document:
1. **Validate** (pure). Failure → `422`, nothing changes.
2. **Plan.** Diff against effective settings into ordered resource steps, each with an undo: bind a new HTTP listener;
   reconfigure or restart a channel (output process + renderers) with new format/NDI names/mode; start/stop data-source
   transports; RossTalk listener on/off; hotkey map (no resource).
3. **Persist pending.** `atomic_write(settings.pending.json)` holding the candidate plus `{candidateRev, sha256}` of the exact
   bytes step 5 will write. `settings.json` is untouched. If this write fails, nothing has been applied: `503` "settings
   could not be saved; nothing changed", and the temp file is removed.
4. **Apply** the steps in order. New resources are acquired **before** old ones are released wherever possible (a new port
   is bound before the old listener closes; a new NDI sender name is created before the old one is dropped), and released
   old resources are **held until the commit point** where the OS allows it (the old listener, the old sender), so most
   undos are a cheap drop of the new resource. If any step fails, the applied steps are undone in reverse (channels
   restarted with their old config, the new listener closed), `settings.pending.json` is moved to
   `rejected/settings-<utc>.json` with a `.reason.txt` naming the failed step, and the response is `500`/`503` with that
   step. Effective settings and `effective_rev` stay exactly as before.
5. **Commit.** (a) `atomic_write(settings.json)` from the candidate: temp write, `fsync`, rename over, `fsync` the
   directory. **The rename is the commit point** (E-054). (b) `atomic_write(settings.last-good.json)`. (c) delete pending.
   At the commit point `effective_rev += 1` and the `settings` event is emitted; held old resources are released (old
   listeners close 2 s later so in-flight requests finish). The app follows a port change through the event.

**Failures during and after apply (E-054; review 2 N3).** Every failure has one declared outcome. The settings actor tracks
the **running resource set** separately from the committed document, so it always knows whether they match.

| Failure | Relative to commit point | Outcome | Running resources | `GET /settings` | Files left | Next start loads |
|---|---|---|---|---|---|---|
| pending write/fsync/rename (step 3) | before | `503`, nothing changed | old | old doc, old rev | settings.json old | old |
| a resource step (step 4) | before | undo all, `500`/`503` naming the step | old | old doc, old rev | pending → `rejected/` | old |
| `settings.json` temp write, `fsync` or rename (5a) | before | **undo all resources**, `503` "applied, but could not be saved; changes undone" | old | old doc, old rev | temp removed; pending → `rejected/` (reason: save failed) | old |
| directory `fsync` after a successful rename (5a, Unix) | after | committed; `200` with warning "saved, but the disk did not confirm it; after a power cut the previous settings may come back"; dir `fsync` retried every 5 s; Health amber | new | new doc, new rev | settings.json new, pending present | new; or, if the rename was lost to a power cut, old (pending's hash ≠ settings.json → "interrupted apply" → `rejected/`), which is the outcome the warning named |
| `settings.last-good.json` write (5b) | after | committed; `200` with warning "last-good not updated"; Health amber; last-good rewritten at the next successful commit or startup apply | new | new doc, new rev | settings.json new, last-good stale | new |
| pending delete (5c) | after | committed; `200`; logged | new | new doc, new rev | pending left over | new; pending's hash = settings.json's → deleted as a committed leftover, nothing rejected |
| an **undo** fails during rollback (old port taken meanwhile, old NDI name can't be recreated, old channel config won't restart) | before | **degraded**: `503` naming the failed step and the failed undo; Health red; top-bar light "Settings not fully applied" (Usopp's wording) | a mix, listed per resource | old doc, old rev, plus `degraded: [{step, error}]` | settings.json old; candidate in `rejected/` with both reasons | old |

In the **degraded** state, settings writes are still accepted: a new `PUT` plans from the running resources (not from the old
document), and "Reapply saved settings" retries the committed document. Neither the API nor the UI ever reports success for
an apply that did not reach the commit point.

**Last-good** means *the last settings that were successfully applied* (live or at startup), never merely "parsed". It is
first created on the first successful startup apply (including the wizard's first save on a clean profile).

**Startup.**
- `settings.pending.json` present → compare its recorded `sha256` with `settings.json`'s bytes. **Equal:** the apply
  committed and only the clean-up was lost; pending is deleted and logged. **Different:** an apply was interrupted before
  its commit point (crash or power loss); pending is moved to `rejected/` with reason "interrupted apply" and startup
  continues with `settings.json`. A crash after the commit point leaves the new `settings.json` and a stale last-good,
  which is fine: it is applied normally and last-good is rewritten.
- Parse → if `schemaVersion` is older: copy the file to `backups/settings.v<N>.<utc>.json` first, migrate in memory, validate,
  apply, then commit as the current version. If the migrated document fails validation or apply, the backup and the
  original stay, and the last-good path below is used.
- `schemaVersion` newer than this build: **refuse and never overwrite** `settings.json`. Load last-good if its version is
  supported (migrating it in memory if older), otherwise built-in defaults; a banner says which, and settings writes are
  held in memory until the user confirms "Replace settings written by a newer noPlayout" (then the newer file is first copied
  to `backups/`).
- Parse or validation failure: load last-good, record exactly what was rejected for Usopp's banner, and keep the rejected file
  in `rejected/`.
- On every path the effective state, the file left on disk and what the next restart will load are defined; the M4 fault
  matrix (§7) checks each.

Other persistence:
- Changing format or NDI mode on a channel with graphics on air needs confirmation, then restarts only that channel's output
  process and renderers, which restore through the cold path (§2.13.3).
- On-air state (the journals, §2.13.2) is appended to `shows/<show-id>.onair.jsonl` (fsync debounced 200 ms) and referenced
  from the show's `onAir` block, for the restore prompt and for supervised engine restarts.
- Logs: `tracing` + `tracing-appender` daily rolling files, keep 14. Copy diagnostics: versions (app, CEF, NDI runtime, OS,
  GPU from CEF), settings with token fields removed, last 500 log lines **with tokens and `?token=` query values redacted**,
  health snapshot.

### 2.12 Exposure and security (production rail 4)
- Default bind and auth follow IDEA §4.2: all interfaces, no token. Under Advanced: localhost only / LAN only / token. This is
  a broadcast control surface like RossTalk; DECISIONS E-034 records the trade-off.
- The app↔engine and renderer↔engine links use per-launch random tokens passed through environment variables, never argv.
  The token-protected internal routes (shutdown, supervisor control) are loopback-only regardless of the user setting.
- Every request that changes state from a non-loopback address is logged with its source address (no bodies, no tokens).
- Graphics are trusted local content, but the CEF pages are only allowed to navigate within the engine origin (popups and
  external navigation are blocked). Network fetches by graphics are allowed, because OGraf graphics may load fonts or data.
- Host-protocol authority (which page's results count) is not a user-facing access setting; it is bound to launch tokens and
  renderer incarnations in §2.14, and holds even on an intentionally open LAN.
- The tablet remote page (§7 M3-R, D-062) adds paired **device tokens** (Control / View only, revocable, admitted only on
  the remote page's routes) and admits the **program** monitor to them over the LAN; preview stays loopback-only. Its
  ADRs amend this section when the slice is built.

### 2.13 Recovery contract (E-043, E-044, E-045, E-052, E-055…E-057; review 1 F1, F2; review 2 N1, N4–N6)

IDEA §3/§6/§9: a crashed renderer is restarted and its state re-sent; heartbeat every 500 ms, restart when missed for 2 s;
crash test "kill the renderer process mid-show; output must recover to the same state within 2 s". This section defines
what "recover", "same state" and "within 2 s" mean, per failure kind, and what noPlayout can and cannot guarantee for an
arbitrary OGraf package.

#### 2.13.1 Failure kinds, detection, measurement origin

| Kind | What fails | Detected by | Detection budget | Recovery path |
|---|---|---|---|---|
| **K1** | active renderer's CEF browser process exits (crash, `kill -9`, `TerminateProcess`) | engine's child-process handle (tokio `Child::wait`: SIGCHLD/pidfd on Unix, process handle on Windows) | ≤ 20 ms | warm promotion |
| **K2** | a CEF child of the active renderer exits (render subprocess killed or crashed) | `on_render_process_terminated` → `Event::PageTerminated` | ≤ 50 ms | warm promotion; the old renderer is killed and rebuilt as standby |
| **K2g** | the active renderer's GPU process crashes or stalls, or paints stop reaching the ring for any other reason (Chromium relaunches the GPU process; paints stop) | output process: a **paint probe** (§2.4, E-057) has been outstanding for 250 ms with no paint newer than the probe in the ring (`PaintStall`). Independent of the scene's damage and of `rafCount`; a static scene answers every probe | ≤ 400 ms from the last paint (100 ms idle before the probe + 250 ms + one slot) | warm promotion; loop guard below |
| **K3a** | the active page's JS main thread hangs; the standby keeps beating | engine: no `Beat` from the active page for 500 ms (2,000 ms while a `load` is pending on that page, since graphics may do heavy synchronous setup) | ≤ 500 ms (≤ 2 s during load); with an action outstanding on both pages, K3a is ruled at the end of D-030's 1 s window (K3b row): ≤ 1.5 s of active silence + one 100 ms tick (ADR 0079; fail line §2.13.5) | warm promotion |
| **K3b** | **poison action**: an action that hangs every replica (the same graphic bug runs in the standby too) | K3a on the active with an action outstanding that both pages stopped before (the same last-dispatched `seq`); decided at the end of the 1 s window after K3a (the active silent for its beat deadline + 1 s, D-030): the active beating again is no failure, the standby past the action or still beating is K3a, both still silent before it is K3b | ≤ 1.5 s (the 500 ms line + the 1 s window) in the steady state; up to ≈ 2.1 s when the poison lands inside a page's 2 s first-beat allowance (K3a itself is then seen late and the window has already run out; CI saw 1,645 and 1,665 ms; ADR 0079) | cold restore **without** that action (quarantined, §2.13.3) |
| **K4** | the active renderer's CEF UI thread or whole process hangs (no crash) | control heartbeat every 100 ms; the ipc thread also posts a task to the CEF UI thread every 100 ms and reports its latency. No Pong, or UI-thread latency > 500 ms | ≤ 500 ms | warm promotion; old process killed |
| **K5** | one NDI sender's `submit_video` blocks (SDK backpressure, a stuck receiver) | output process progress monitor: submit in flight > 250 ms (`SenderStall`); in flight ≥ 2 s (`SenderStuck`) | ≤ 250 ms / 2 s | **slow** (returns within 2 s): that plane misses frames, the other plane and the sender's ownership are untouched, nothing is recreated. **Stuck** (≥ 2 s): the engine recycles the whole output process (kill, respawn, ≈ K6); see §5.4 (E-055) for why and what it costs |
| **K6** | the output process exits or hangs | engine child handle, or no Pong for 500 ms | ≤ 500 ms | respawn the output process (no CEF; renderers keep painting into their rings); NDI sources reappear and receivers reconnect |
| **K7** | the engine exits | the app's supervisor | as E-033 | supervised engine restart, cold restore of every channel (R17, 5 s budget) |

**Renderer start-up bound (D-028, ADR 0075).** From a renderer's configure until its program page's first `PageLoaded`, the
K3a first-beat test and K4's UI-thread-latency test do not apply; instead the renderer fails if it has not loaded 5 s after
configure (recorded as K4 if its UI thread is still blocked, else K3a). K1, K2 and K4's missed-Pong test apply throughout.
After the first load nothing changes; K3a's first-beat allowance (2 s) is timed from that load. A renderer in its own
start-up is not on air (engine start, cold restore: the output holds the last frame), so the cost is detection at 5 s instead
of 1–2 s for a renderer that hangs while starting.

IDEA's watchdog numbers are kept as upper bounds and tightened: the control heartbeat runs every 100 ms (≤ 500 ms as IDEA
says), and a renderer is replaced after 500 ms of missed heartbeat, which is always before IDEA's 2 s. Failing over early is
cheap: the cost of a false alarm is a few held frames plus a standby rebuild, and the rebuild turns the instances already on
air into replayed copies on the new standby (§2.13.3a). That is why detectors must not fire on healthy states (the static-scene
control in §2.13.6), not merely fire fast.

**Loop guard (K2g and any repeat).** If a newly promoted renderer fails the same way within 10 s of its promotion (for
example a machine-wide GPU fault that stalls both copies), the engine does not promote back and forth. It holds the last
frame, cold-restores onto a fresh renderer up to 3 times with 2 s / 5 s / 10 s backoff, then sets the channel red
("Renderer can't draw") with the output still holding. Health counts every attempt.

**Measurement origin (t0)** for every recovery test: the harness's monotonic clock reading taken immediately before it
injects the fault (the `kill`/`TerminateProcess` call, `SIGSTOP`, the dispatch `ts` of a test `hang` action, or a
`fault-inject` hook in a test build). **Restored (t1):** arrival time, at an independent NDI receiver process on the same
machine (same monotonic clock), of the first frame whose pixels decode (§5.5, recovery-probe and Basketball checks) to the
expected state and after which the state stays correct for 2 s. **Outage = t1 − t0.** Also recorded per run: whether the
receiver saw any gap in frame arrival > 100 ms (source continuity; must be none for K1–K4), held frames, and which path ran.

#### 2.13.2 What the engine keeps: the on-air journal

For every live instance the engine keeps a **journal**: `load` (graphic id + version hash, `dataAtLoad`,
`renderCharacteristics`) followed by **every action dispatched to the authoritative page**, in `seq` order, each with its
`ts` (§4.3), params and committed result. It is **never capped and never silently truncated.**
- Actions the engine rejected before dispatch (unknown custom action id, payload fails its schema) are not journalled; the
  graphic never saw them.
- Actions that failed or timed out in the graphic **are** journalled and replayed, because the graphic saw them and may have
  partly applied them. A replay result whose status class differs from the original is counted as `replay_divergence`.
- **No compaction** of a third-party graphic's journal: merging consecutive `updateAction`s is not provably equivalent (a
  graphic may count updates or react to intermediate values). Compaction happens only where equivalence is declared by the
  graphic itself (§2.13.4).
- Size: a journal entry is typically < 1 kB. Health shows each instance's journal length and the estimated cold-restore
  replay time (measured replay rate from S7). Above 50,000 entries for one instance Health warns ("Restoring Scorebug after a
  crash would take about 9 s"); nothing is dropped.
- Persistence: appended to `shows/<show-id>.onair.jsonl` (one line per entry, fsync debounced 200 ms) and dropped for an
  instance when it is disposed. Declared checkpoints (E-056) are journal entries too; a rebuild starts from the newest valid
  one and replays only the tail after its `frontierSeq`; the head stays, for the load-frontier fallback (E-059). The show's
  `onAir` block points at it. Engine restarts and the
  cold-start restore prompt read it.

#### 2.13.3 Restore paths

- **Warm promotion** (K1, K2, K2g, K3a, K4). The engine sends `Activate{inc}` to the output process (it reads the standby's
  ring from the next slot) and `Role{active}` to the standby (full paint rate; its program page's results become
  authoritative at a `seq` barrier, §2.14). Until the first fresh paint arrives, the output holds the last good frame. The
  failed renderer is killed (whole process tree) and a **replacement standby** is started and rebuilt behind it (Health
  "Standby: rebuilding", then its eligibility, §2.13.3a). The preview browser always lives in the standby: at promotion the
  new active closes its preview browser and the new standby opens one, so the Preview monitor shows "Preview restarting…"
  for the rebuild (seconds; it is not on air).
- **Cold restore** (no promotable standby: a second fault during a rebuild, K3b, K7, a format change, standby turned off). A
  new renderer gets a snapshot: per layer, `load(dataAtLoad)`, then the instance's declared checkpoint restore if it has one
  (E-056), then the journal (or its tail after the checkpoint) replayed in order with `skipAnimation: true`, then the live
  stream (§2.14 handoff). A checkpoint-declaring instance with no valid checkpoint yet is restored from its **load
  frontier**: the whole journal with original `ts` (E-059, §2.13.4). For **K3b** the action in flight when both replicas
  hung is marked `quarantined` and left out of
  the replay; the instance is restored to its state before that action, and the On-air strip shows "‘Show message’ froze
  this graphic and was skipped". The output holds the last good frame throughout.
- **Rebuild of a replacement standby, late join and reconnect** of a web page or the preview use the cold-restore procedure
  into that page only. None of them is authoritative while it rebuilds.

#### 2.13.3a Recovery fidelity and standby eligibility (E-052; review 2 N1; Caleb D-015 Q1/Q2)

Rev 2 treated "the standby is alive and has sent `Synced`" as "the standby holds the same state". Review 2 showed that is false
after the first failover: the replacement standby rebuilt the instances already on air by replay, so a third-party graphic's
own clock in it is short by however long that clock had been running at rebuild time. Rev 3 tracks this explicitly.

**Fidelity of one copy.** For every page `p` (each renderer's program page, each web output, the preview) and every live
instance `i`, the engine records how `p` came to hold `i`:

| Fidelity | How the copy was made | Exact for |
|---|---|---|
| `live` | `p` executed `load(i)` and every later action of `i` as they were issued, in real time (no rebuild of `p` since `i` was loaded) | everything, running self-timed state included, within the action-delivery skew between pages (target ≤ 1 frame, measured in S7a) |
| `checkpointed` | `p` restored `i` from a declared checkpoint plus the timed tail (E-056, §2.13.4) | everything, by the graphic's own declaration; for noPlayout-built (Designed) graphics by construction, and tested |
| `replayed-timed` (rev 4, E-059) | `p` rebuilt a checkpoint-declaring `i` from its **load frontier**: `load` and the whole journal, every entry with its original `ts` and `replay: true`. Used before `i`'s first checkpoint exists and when every stored checkpoint is invalid (§2.13.4 step 4) | the same as `checkpointed`, by the same declaration (the Designed time model); for Designed graphics by construction, and tested |
| `replayed` | `p` rebuilt `i` by replaying its journal with `skipAnimation` | durable inputs (graphic version, data incl. data-source fields, layers, cue, step/phase) and the effects of every dispatched action (Basketball `addPoints` ×257). **Not** time a graphic runs by itself (below) |

**Time exposure of an instance: declared timers (rev 4, E-058; review 3 N7).** Whether a `replayed` copy is exact depends
on whether the graphic keeps time by itself, and in which of its parts. The engine cannot see inside a third-party graphic,
so it uses the graphic's declaration of **every timer it can start**, and assumes the worst without one. (Rev 3's
single-trigger `selfTimedAfter` form is withdrawn: it let the scorebug's message auto-hide go undeclared, so a rebuilt copy
was called Exact while it showed an expired message again. Review 3 reproduced this with the unmodified graphic.)

- `"v_noplayout": {"time": "none"}`: the graphic starts no timer and reads no elapsed time. Nothing it shows depends on
  time except **finite animations started by an action** (in/out, step, update and effect animations with a fixed
  duration and no iterations), and a replayed copy lands on their end state. A replayed copy is **exact**.
- `"v_noplayout": {"time": {"timers": [...]}}`: the graphic lists every timer, each with the entry points that start it:

  ```json
  {"time": {"timers": [
    {"id": "clock",   "kind": "clock", "label": "clock",
     "startedBy": {"actions": ["startClock"], "dataTrue": ["clockRunning"]}},
    {"id": "message", "kind": "timer", "label": "timed message",
     "startedBy": {"actions": [{"id": "showMessage", "payloadGt": {"autoHideSeconds": 0}}]}}
  ]}}
  ```

  - An `actions` entry is an action id (custom actions, or OGraf's own such as `playAction`). It may carry `payloadGt`: the
    action starts the timer only when that payload field, after the engine's schema validation, is a number greater than
    the value. **A missing or non-numeric field counts as starting the timer**, so the condition can only narrow "every
    call" where the payload proves no timer was armed, never widen it.
  - `dataTrue` names data fields whose truthy value, in `dataAtLoad` or after any `updateAction`, starts the timer.
  - A timer is **exposed** in a `replayed` copy from the first journal entry that matches one of its entry points. It stays
    exposed for the instance's life. No healing is assumed, even for a one-shot timer that would later expire in both
    copies (E-058 records why). A replayed copy is exact only if **none** of its timers is exposed.
  - `kind: "clock"`: the timer counts elapsed time into a displayed value. An exposed clock is short by at most `L` (below),
    and the flag carries that bound.
  - `kind: "timer"`: any other time-driven behaviour (an auto-hide, a dwell/auto-advance). An exposed timer **may differ**
    in any way while the instance lives: a message the live copy already hid can appear again in the rebuilt copy for its
    full duration, and a ticker can show a different item. No bound is claimed.
- `"v_noplayout": {"recovery": "checkpoint"}`: copies are `checkpointed` or `replayed-timed`, never plain `replayed`
  (§2.13.4, E-059).
- **No declaration** (any third-party graphic by default): one implicit timer `{id: "self", kind: "timer"}`, exposed from
  `load`. Its flag reads "⟨graphic⟩ may differ (own timing)" and shows the replay age as information, not as a bound,
  since nothing says what the graphic times.

**Flags are per timer.** The fidelity record, the standby indicator, the On-air strip and a web output's row name the
exposed **timers** of each instance, not just the instance. A data-fed scorebug that showed a timed message reads
"Scorebug: timed message may differ" and reports its clock exact. A self-run clock reads "Scorebug clock up to 8 min 2 s
behind". A data-fed clock is never reported inexact because another timer in the same graphic is exposed, and an exposed
message timer is never reported with a clock's `L` bound.

Declarations come from the graphic's manifest (`^v_` keys are allowed by OGraf v1, §2.13.4) or from an optional per-package
sidecar, `noplayout.recovery.json` next to the manifests, so a package we cannot edit (third-party), or one we keep exactly as
supplied (the Basketball fixture, D-012's sha256, so tests exercise what Caleb ships), can still be declared. The sidecar is
hashed into the graphic version; Health shows
"recovery declared by sidecar". A wrong declaration produces a wrong "exact" claim, so the fixture declarations are covered
by the recovery tests (§2.13.6) and by a declaration audit (below).

**Basketball declarations, audited (rev 4).** Read in the six unmodified graphics and their shared `lib/ograf-base.mjs`
(byte-identical in all six): every way to start a timer or read elapsed time, i.e. `setTimer`/`setRepeat` (the library's
wrappers; their own bodies are listed as wrappers), `setTimeout`/`setInterval`, `requestAnimationFrame`, `performance.now`,
`Date`, Web Animations with `iterations`, and CSS animations or transitions. The graphics stay unmodified; only the sidecar
declares them.

| Graphic | Self-timed behaviour found in the source | Entry points | Sidecar declaration |
|---|---|---|---|
| `bball-scorebug` | **Game and shot clock.** A 50 ms `setRepeat` tick, armed at `load`, takes `performance.now()` deltas off `gameMs`/`shotMs`, but only while `running`; it stops itself at 0:00 (`_onTick`, `_setRunning`) | `startClock`; `clockRunning` truthy at load or by `updateAction` | `clock`, kind `clock`, `startedBy {actions: [startClock], dataTrue: [clockRunning]}` |
| `bball-scorebug` | **Message auto-hide** (review 3 N7). `showMessage` with `autoHideSeconds > 0` arms a `setTimer` that calls `hideMessage` with no engine action (`showMessage`) | `showMessage` with `autoHideSeconds > 0` (manifest schema: number, 0–600, default 0) | `message`, kind `timer`, `startedBy {actions: [{id: showMessage, payloadGt: {autoHideSeconds: 0}}]}` |
| `bball-scorebug` | Otherwise only finite animations: score flash and "+N" badge (≤ 1.5 s, not run under `skipAnimation`), possession, bonus tag, the lift above the ticker, message in/out | — | covered by the two timers above |
| `bball-ticker` | **Dwell auto-advance.** `_schedule` arms a `setTimer` of `dwellSeconds` (default 6) that flips to the next item and re-arms itself. It arms only while visible, unpaused and with ≥ 2 items (`onShown`, `apply`, `_flip`) | `playAction`: every arming path needs `visible`, which only `playAction` sets; `nextItem`/`previousItem` while hidden only change the index | `dwell`, kind `timer`, `startedBy {actions: [playAction]}` |
| `bball-matchup` | none: in/out and two-step animations (`anim`/`stagger`, fixed durations, no iterations) | — | `time: none` |
| `bball-stat-card` | none: in/out animations, `countUp` (a `requestAnimationFrame` loop bound to a finite Web Animation, ≤ 900 ms) and an update flash (1,000 ms), all skipped under `skipAnimation` | — | `time: none` |
| `bball-lower-third` | none: in/out animations | — | `time: none` |
| `bball-sponsor-bug` | none: in/out animations; no sponsor rotation or cycling | — | `time: none` |
| `lib/ograf-base.mjs` (all six) | `whenImagesReady`'s 3 s `setTimeout` bounds how long `load`/`updateAction` waits for images; it changes no displayed state. `countUp`'s rAF loop is bound to a finite animation (stat card row). `setTimer`/`setRepeat` are the wrappers themselves | — | not timers; listed in the audit file with those reasons |
| `preview.html` (package root) | a development preview page; no OGraf host loads it | — | excluded from the scan by name, with that reason |

**Declaration audit (CI gate, rev 4).** The sidecar ships with `noplayout.recovery.audit.json`. It lists every match of the
patterns above in the package's sources by file and line hash, each mapped to a declared timer or to a written reason it is
not one (the table above, as data). A CI test rescans the package and **fails on any unlisted match or any declared timer
with no match**, so a package update that adds a timer cannot keep a stale sidecar. The scan is a tripwire, not a proof: a
timer reached through an alias would slip past it. The recovery tests (§2.13.6) are the proof for this package.

**Time shortfall bound.** For an exposed `clock` timer of instance `i` replayed into page `p` at engine time `t_rebuild`,
with `t_expose` the `ts` of the first journal entry that started that timer, the copy's self-run time can be short by up to
**`L(p, i) = t_rebuild − t_expose`**. The bound is fixed at rebuild: after it, the copy keeps time at the right rate, so the
error neither grows nor heals. It grows with how old the instance was when `p` was rebuilt (its *replay age*), not with the
time since the failure. Example: a self-running Basketball game clock started at the tip; the first renderer failure is at
8:00 of the half. The replacement standby is rebuilt at about 8:02, so `L = 8 min 2 s` for the scorebug in that standby.
A second failure at any later point in the half puts a clock on air that shows 8 min 2 s more time remaining than the real
clock; the On-air strip says so (below). Data-fed clocks (the Basketball scorebug with `clockRunning: false` and `gameClock`
pushed from OES, D-008) never start the `clock` timer, so `L = 0` for the clock on every path. A timed message shown by
that same scorebug exposes its `message` timer, which is flagged on its own ("may differ", with the replay age for
diagnostics, not as a bound) and does not make the clock inexact.

**Standby eligibility.** Three states, recomputed on every load, dispose, rebuild and divergence event, shown on the On-air
strip's standby indicator and in Health *before* any failure:

| State | Condition | On the next active-renderer failure (K1, K2, K2g, K3a, K4) |
|---|---|---|
| **Exact** | the standby is running, has sent `Synced` and is caught up (below), beats, is not `diverged`, and for every on-air instance its copy is `live`, `checkpointed`, `replayed-timed`, or `replayed` with no exposed timer | warm promotion; ≤ 2 s (targets §2.13.5) **and the same state in every class**. This is the guarantee Caleb approved (D-015 Q1) |
| **Ready, inexact** | as Exact, except one or more on-air instances are `replayed` with at least one exposed timer | warm promotion, same ≤ 2 s; durable inputs and action effects identical; each exposed timer is flagged on the On-air strip by name: an exposed clock comes back short by up to its `L` ("Scorebug clock may be up to 8 min 2 s behind"), any other exposed timer may differ ("Scorebug timed message may differ"; Usopp's wording) |
| **Not ready** | rebuilding, not yet `Synced`, not beating, `diverged` and not yet rebuilt, or absent | cold restore (§2.13.3), ≤ 2 s target not guaranteed; exposed timers flagged the same way, a clock's `L` = the replay age at that restore |

The standby indicator reads "Standby: exact" (green), "Standby: ready — not exact for Scorebug clock (up to 8 min 2 s)" or
"Standby: ready — not exact for Scorebug timed message" (amber), or "Standby: rebuilding / not ready" (amber/red), so the
operator learns of an inexact standby while there is still time to act, not after the second failure.

**Caught up (ADR 0068, ADR 0079).** A standby is caught up when it has applied the channel's *settled* `seq` (the newest
one dispatched at least 500 ms ago; a newer action is in flight to it, not behind), **or** when it has accepted that `seq`
live and every action it is still running up to there is one the channel has not finished either: unanswered by the
active, or committed less than 500 ms ago. The page says so in its beat (`acceptedSeq`, `outstanding`, §4.3) and the bus
knows which seqs are in flight. Finishing an animation is not a state input: two replicas that started the same
`playAction` on the same state end in the same state, so a standby running the same ≈ 1.4 s intro as the active is Exact
or Ready-inexact by its fidelity, not Not ready, and a failure inside the intro is a warm promotion onto the copy that is
already running it (its own result then commits, §2.14). A standby still running an action the active finished more than
500 ms ago is behind (starved, or diverged) and Not ready, as is one whose beat omits the fields (an older page, or more
than 16 outstanding actions). K3b (§2.13.1) keeps judging the standby by `lastAppliedSeq` and its beat; a poison action
stops the standby's beats, so it is never eligible.

**When exactness comes back.** An inexact copy of `i` becomes exact again only when:
1. `i` ends and is loaded again (taken out and back in, a new `generation`): every page then holds the new instance `live`.
   This is the operator's remedy, and the indicator says so ("re-take Scorebug in a break to make the standby exact");
2. `i` has a declared checkpoint: the replacement standby restores it `checkpointed` (or `replayed-timed` before the first
   checkpoint) during its rebuild, so it is never inexact in the first place; or
3. `i` is disposed with no successor.

Nothing else restores it: rebuilding the standby again replays again, and the divergence check (§2.13.4) can prove a copy
differs but never that it matches, so it is never used to declare a copy exact. If a copy cannot be made exact, the standby
stays **Ready, inexact** and is still promoted on a failure, because it is still faster than a cold restore and identical
in everything but the flagged timers.

**Web late join and reconnect.** Web output pages follow the same rules per page. A web output opened (or reconnecting) at
time `t_join` holds every exposed instance `replayed`, with `L = t_join − t_expose` for an exposed clock: a self-running
scorebug clock in a web output opened 15 min after the tip runs 15 min short in that page for as long as that instance
lives, and a page opened just after a timed message expired shows that message again for its duration, flagged. The web
output's row in Outputs, Health and (if that web output is marked on-air) the On-air strip carry the flags. Data-fed and
Designed clocks are exact in web outputs too (`L = 0`). Web pages never feed NDI, so this never changes the program output.

**What is guaranteed, in one paragraph (D-015).** A single failure of the active renderer with an **Exact** standby restores
the same picture, running clocks included, within 2 s. That holds for the first failure of the session, and again after
any rebuild for which the standby returns to Exact (every instance on air has no exposed timer, is checkpointed or
`replayed-timed`, or was loaded after the rebuild). For a third-party graphic that keeps its own time and was on air
before the rebuild, the second failure is still fast and still keeps scores, steps and data, but its own clock can be
short by the replay age `L` and its other timers (a timed message, a ticker's dwell) may differ; each is flagged by name
before and after the failure. Live clocks therefore belong in data (a Show clock variable from M4.5-S1, OES from
M4.5-S2) or in noPlayout-built graphics, which are exact on every path (at first air: "Game clocks at first air",
below). If S9 succeeds (time-faithful replay
under virtual time, §2.13.4), `replayed` copies of
third-party graphics could count as `replayed-timed` too, and the Ready-inexact state would become rare; nothing is
planned on that.

| State class | `live` copy | `checkpointed` / `replayed-timed` copy | `replayed` copy (replacement standby, cold restore, late join) |
|---|---|---|---|
| Durable inputs: graphic version, data incl. data-source fields, layers, cue, step/phase as committed | exact | exact | exact |
| Effects of every dispatched action, e.g. Basketball `addPoints` ×257 changing the score through its own `updateAction` | exact (executed live) | exact | exact (uncapped journal), for graphics that are deterministic given the same action sequence |
| Time a graphic runs by itself: a clock started by `startClock`, a message auto-hide, a ticker's dwell | exact within skew (≤ 1 frame target) | exact (E-056, E-059) | exact if none of its timers is exposed; otherwise flagged per timer: an exposed clock short by up to `L`, any other exposed timer may differ |
| Clocks fed from data, and every noPlayout-built (Designed) graphic | exact | exact | exact |
| Non-deterministic graphics (random numbers, external fetches) | as live | as declared | may differ; divergence flagged when detected |

The flags are the point: when noPlayout cannot rebuild something, the operator is told on the On-air strip, not only in a
log. (All operator-facing strings in §2.13 are placeholders; Usopp owns the wording and placement, §9.)

**Game clocks at first air (D-031, amended by D-060).** The OES feed (M4.5-S2) comes after first air, so the first
shows have no OES feed and Q2's "feed the clock from OES" route does not exist yet. M4.5-S1 is built before first air
(D-060), so from S1 noPlayout itself can feed a clock as data: a **Show clock variable** linked to the scorebug's
`gameClock` (and `shotClock`). A game clock at first air is run in one of four ways, and they are not equally exact
across a failover. "Exact" means to the displayed unit, within a `live` copy's action-delivery skew (≤ 1 frame target);
nothing here changes the D-015 rules above, it only says which row applies.

| How the game clock is run at first air | First failure of the session (standby `live`) | A later failure served by a replacement standby, or a cold restore |
|---|---|---|
| **The Basketball scorebug's own clock**, started, stopped and set from the operator screen (`startClock` / `stopClock` / `setClock` custom-action buttons), a Companion button or the API, or loaded with `clockRunning: true`. The only way before M4.5-S1 | **exact** | **not guaranteed.** The replacement standby is *Ready, inexact* for the clock; after the failure the clock can be short by up to `L` = time from the clock's first start to the rebuild (≈ 8 min 2 s for a first failure 8 min into the half). Flagged by name on the standby indicator before, and on the On-air strip after |
| **The scorebug fed as data by hand** (`clockRunning: false`, `gameClock` pushed by `updateAction` through the API or the data form) | **exact** | **exact** (durable input, `L = 0`). But a running clock needs an outside program updating `gameClock` at least every displayed unit; typed into the data form it is only practical while the clock is stopped. From M4.5-S1 the next row replaces this |
| **A Show clock variable linked to the scorebug** (M4.5-S1, D-060; `clockRunning: false`, `gameClock`/`shotClock` linked to the Game clock / Shot clock variables, which run on the engine's server clock and are started, stopped, set and reset over the variable API, Companion or the Variables panel) | **exact** | **exact** (durable input, `L = 0`; after any recovery the engine pushes the current effective data, so the clock shows the current time, not the journal's). It also keeps running while the scorebug is off air and survives OUT → TAKE and an engine restart (ADR 0173) |
| **A Designed clock** built in M5's editor (count up/down, started, stopped and set by its own actions or a bound field) | **exact** | **exact** on every path (`checkpointed` / `replayed-timed`, the Designed time model, §2.13.4) |

So before M4.5-S1 the only clock that is exact through every failover without outside help is a Designed one; from S1
a linked Show clock variable is the data-fed row, exact on every path; the S1 Basketball fixture show runs its game and
shot clocks that way and hides the scorebug's own clock actions (ADR 0174). The
scorebug's own clock is exact through the first failover of a session and then carries the amber standby flag until the
scorebug is re-taken (a new instance is `live` everywhere; the operator then sets the clock with `setClock`). A `setClock`
of the game clock (and the shot clock, if shown) during a stoppage also puts the right value back on air and in the
replacement standby, because both receive it live, but the indicator stays amber: exposure never heals by assumption
(E-058). How closely an operator-run clock follows the arena clock is the operator's start/stop timing; noPlayout adds no
error to it except the flagged `L` above (a clock variable has no `L`). M6-Mac's soak still drives the
scorebug's own clock from a scripted show over the API (D-031 (2)); driving the soak's clock through a linked Show clock
variable instead is an allowed alternative with the same bar, not a change of bar. The §2.13.6 cases cover every row
before first air.

#### 2.13.4 Declared checkpoints, the Designed time model, replica divergence

- OGraf v1 has no way to ask a real-time graphic for its internal state or to seek its clock, so noPlayout cannot rebuild
  elapsed time inside an arbitrary third-party graphic by replay (§2.13.3a). Clocks **driven by data** restore exactly
  because the clock value is durable input. Caleb accepted this limitation for third-party self-run clocks (D-015 Q2).
- **Declared checkpoints (E-056; review 2 N5).** The OGraf manifest schema at 945f8bb allows vendor keys matching `^v_.*`
  (checked in `v1/specification/json-schemas/graphics/schema.json`). A graphic may declare
  `"v_noplayout": {"recovery": "checkpoint"}` and implement two custom actions, `v_noplayout_checkpoint` and
  `v_noplayout_restore`. The protocol:
  1. **Consistent cut.** The engine asks the authoritative page's host runtime for a checkpoint of instance `i` every 10 s
     or 100 actions. The host takes it only when `i` is **quiescent**: every action of `i` it has dispatched has resolved.
     It never holds back an on-air action to get there; if `i` is not quiescent, it retries at the next action boundary
     (Health warns "checkpoint overdue" after 30 s, and the journal tail simply stays longer). At the cut the host calls
     `v_noplayout_checkpoint`; the graphic must build its state object synchronously, before its first `await`, so no other
     action of `i` can interleave (JS runs one task at a time). The host stamps the result with
     `frontierSeq` (the highest `seq` of `i` dispatched and resolved before the cut) and `cutTs` (server time of the cut, from
     the page's `TimeSync` offset, §4.3). The engine stores `{state, frontierSeq, cutTs}` in the journal and keeps the
     journal tail `seq > frontierSeq`. Actions that resolve out of order change nothing (rev 4, review 3 N8): the cut
     waits until **no** action of `i` is unresolved, so `frontierSeq` is the highest `seq` dispatched to `i`, every
     action `≤ frontierSeq` is inside the state and every action `> frontierSeq` is in the tail, each exactly once. A
     request that finds a lower `seq` still pending after a higher one resolved answers `CheckpointDeferred`.
  2. **Restore.** `load(dataAtLoad)` → `v_noplayout_restore {state, cutTs, nowTs}` → tail actions `seq > frontierSeq` in
     order, each with its **original `ts`** and `replay: true`, with `skipAnimation: true` → live stream. A checkpoint
     whose `frontierSeq` is not a resolved action of `i`, or that fails to restore (non-200 or `PageError`), is
     discarded: Health counts `checkpoint_discarded` (a bug in the graphic or in our runtime library, never silent), the
     instance is disposed in that page and loaded again, and the next older stored checkpoint is tried, ending at the
     load frontier (step 4). (Rev 3's fallback to a plain `replayed`, flagged copy is withdrawn for checkpoint-declaring
     graphics, E-059.)
  3. **Time-faithful tail.** Restoring the state object puts the graphic at `cutTs`; the tail must not lose the time
     between `cutTs` and now. A graphic that declares checkpoints must therefore compute its time-dependent state from
     action `ts` and the host's `serverNow()`, not from its own `performance.now()` deltas: a running clock is stored as
     `{running, valueAtTs, ts}` and displayed as `valueAtTs ± (serverNow() − ts)`. Replaying `startClock` with its original
     `ts` then yields the same displayed value as the live copy.
  4. **Before the first checkpoint, and as the last fallback: the load frontier (rev 4, E-059; review 3 N8).** No
     checkpoint is taken at `load`. Until `i` has a valid stored checkpoint, its restore point is the load itself:
     `load(dataAtLoad)` with the load's original `ts` (`loadTs`, §4.3) and `replay: true`, then **every** journal entry of
     `i` in `seq` order with its original `ts`, `replay: true` and `skipAnimation: true`, then the live stream. Under the
     Designed time model this is the same computation as step 2 with the cut at the load, so the copy is exact by the same
     declaration; the engine records it as **`replayed-timed`** (§2.13.3a) and raises no flag. The whole journal of a
     checkpoint-declaring instance is kept for its life for this purpose (checkpoints shorten the normal restore; they
     never drop the head). Outcome table:

     | Restore point available | Path | Fidelity | Flag |
     |---|---|---|---|
     | a valid stored checkpoint | step 2 | `checkpointed` | none |
     | none yet (death, rebuild or web join in `i`'s first 10 s / 100 actions) | load frontier | `replayed-timed` | none |
     | stored checkpoints, all invalid or failing to restore | each discarded (`checkpoint_discarded` in Health), then load frontier | `replayed-timed` | none on air; Health amber for the discard |

     A checkpoint-declaring graphic whose timed full replay differs from its live copy is breaking its own declaration.
     The M5 property and edge tests below are what catch that, and the divergence check may flag it (never prove it
     equal); it is the R24 hazard, handled as a bug, not as a flag.
- **The Designed time model.** Every graphic exported by M5's editor uses this time model through noPlayout's runtime
  library (`serverNow()` and `ts` are supplied by `ograf-host.js`; exported graphics run in other OGraf hosts using the
  same values from `performance.now()` and the receipt time). Every Designed graphic declares `recovery: "checkpoint"`, so
  noPlayout's own graphics are `checkpointed`, `replayed-timed` or `live` in every page and restore exactly on every path.
  Acceptance (M5): a property test drives random action sequences with random `ts` gaps, clock starts/stops and
  checkpoints into a live page and, at random instants, into a freshly restored page, and requires identical rendered
  state (clock values equal to the displayed unit) at the same server time; plus kill → rebuild → wait → second kill with
  a Designed clock graphic on air, which must show no shortfall; plus the two deterministic edge tests of §2.13.6 (failure
  or web join before the first checkpoint, and out-of-order resolution during a checkpoint request).
- `"v_noplayout": {"updateCompaction": true}` likewise allows merging consecutive updates. Third-party graphics without these
  keys get the full journal.
- **S9 (spike, not relied on):** time-faithful replay of third-party graphics through the DevTools virtual-time API
  (`Emulation.setVirtualTimePolicy` via `BrowserHost::execute_dev_tools_method`, present in cef 156.7.0): replay the journal
  with virtual time advanced by the recorded `ts` deltas, then return to real time. Fails if the switch back to real time
  makes `performance.now()` jump or breaks animations; then the §2.13.3a limitation stands as approved.
- **Replica divergence.** Every 6th slot the output process compares 64×36 luma thumbnails of active and standby paints. A
  difference above tolerance for 2 s marks the standby "diverged" (Not ready, §2.13.3a). A diverged standby is rebuilt; if
  it diverges again for the same instance, that instance is labelled non-deterministic in Health and the standby is promoted
  on a failure anyway (it is still the better recovery option), as Ready, inexact for that instance. A matching thumbnail
  is never taken as proof that two copies hold the same state: a stopped clock, a hidden counter or a layer off-screen
  look the same while differing.

#### 2.13.5 Time budget per stage (estimates until S7 measures them)

| Stage | Warm, K1 | Warm, K3a/K4 | Warm, K3a mid-action (ADR 0079) | Cold restore |
|---|---|---|---|---|
| Detection | ≤ 20 ms | ≤ 500 ms | ≤ 1,600 ms (500 ms + D-030's 1 s window + one 100 ms tick) | per kind |
| Decide + `Activate`/`Role` messages | ≤ 5 ms | ≤ 5 ms | ≤ 5 ms | — |
| Spawn renderer + CEF initialize | — | — | — | est. 300–800 ms |
| Page + host runtime + graphics load (Basketball package: 6 graphics, 4.6 MB on disk, 111 files of which 75 are fonts/images, from loopback HTTP) | — | — | — | est. 200–1,000 ms |
| Journal replay with `skipAnimation` | — | — | — | est. ≤ 1 ms per action (≈ 0.3 s for 257), measured |
| First fresh paint at full rate | ≤ 3 slots (50 ms) | ≤ 3 slots | ≤ 3 slots | ≤ 3 slots |
| Output picks it up | ≤ 1 slot (17 ms) | ≤ 1 slot | ≤ 1 slot | ≤ 1 slot |
| NDI transport + receiver decode | ≤ 50 ms, measured | ≤ 50 ms | ≤ 50 ms | ≤ 50 ms |
| **Total, target / fail** | **≤ 150 ms / > 500 ms** | **≤ 650 ms / > 1,000 ms** | **≤ 1,750 ms / > 2,000 ms** | **≤ 2,000 ms target, not guaranteed** (est. 0.6–2.5 s) |

**Warm K3a mid-action (ADR 0079).** When the active page hangs while an action is still outstanding on both pages (a
`play` in a long intro or outro) and the standby keeps beating, D-030 cannot tell a starved page from a poison action at
the 500 ms K3a tick: it watches both pages for 1 s and only then promotes warm onto the standby, which is still running
the action. The output holds the last good frame for that whole time, so **on air a renderer hang during an outstanding
action freezes the picture for about 1.5 s, not about 0.5 s**. The fail line is the K3a line plus that window
(1,000 + 1,000 ms = 2,000 ms), which is also the 2 s warm bound of D-015 Q1. Measured on the M2 mini (S7a kind
`k3a-mid-intro`, 2026-12-01, 20/20 warm): outage p50 1,496 / max 1,565 ms. Every other kind keeps its line: a crash (K1,
K2) or a GPU/UI hang (K2g, K4) during the same intro is promoted at its own speed (measured for the kills on the mini:
`kill-mid-intro` max 32 ms, `kill-mid-intro-k1` max 25 ms).

The IDEA crash test (one kill mid-show) takes the warm path with an **Exact** standby, so the 2 s same-state bound is met
with a wide margin if S7 confirms the estimates. The cold path is reached only when the standby is **Not ready** (§2.13.3a):
a second fault inside the replacement's rebuild window (est. 0.6–2.5 s, the cold-restore column), a poison action, an
engine death or a deliberate channel restart. Its time is measured and reported as best effort (D-015 Q1). Note that the
*time* limitation for third-party self-run clocks is **not** confined to that short window: it applies to every later
failure served by a replacement standby, with the replay-age bound `L` of §2.13.3a.

**Gate (not a fallback):** S7 runs in M1 on Windows 11, macOS arm64 and Linux (and the macOS Intel CI lane, informational),
with the Basketball show's on-air set (scorebug + ticker + sponsor bug). If the warm path misses its fail line on a supported
OS, the architecture is revisited before M2 starts. A failed M6 crash test is not an acceptable way to find out.

#### 2.13.6 Recovery tests (each named again in its milestone)
- Basketball `addPoints`: load `homeScore: 10`, play step 0, `addPoints(home, 1)` ×257. Kill the active renderer (K1): the
  receiver shows **267** at step 0. Repeat with the standby disabled (forces the cold path): still **267** (uncapped
  journal). Rev 1's design produces 10 here (review 1's probe).
- Basketball `startClock` (self-run): start a 60 s game clock, wait 20 s, K1: the receiver's clock region matches a reference
  render of 0:40 ±1 displayed unit; cold path: the instance carries the elapsed-time flag with `L` ≈ 20 s (the test
  asserts the flag and its bound, not a silent 1:00).
- **Kill → rebuild → wait → second kill (N1)**, each with the standby indicator checked before every kill:
  1. self-run Basketball clock (`startClock` at t = 0, 10 min game clock): K1 at t = 20 s → clock exact (standby `live`);
     replacement rebuilt by ≈ t = 22 s; indicator must read *Ready, inexact, up to ≈ 22 s* before the second kill; wait
     60 s; K1 again → the clock is short by `L` within ±1 displayed unit of the recorded bound, and the On-air flag names it.
     The test fails if the standby claims Exact, or if the shortfall exceeds the flagged `L`;
  2. the same clock, but take the scorebug out and back in after the rebuild → indicator returns to *Exact*; second K1 →
     exact;
  3. data-fed scorebug (`clockRunning: false`, `gameClock` pushed by the OES simulator, D-013), no timed message: both
     kills exact, indicator *Exact* throughout. Before M4.5-S2 (M1 through M6-Mac, D-031) the harness plays the
     simulator's role and pushes the same `gameClock` values with `updateAction` over the API; from M4.5-S2 the simulator
     feeds them through a real transport. From M4.5-S1 the case also runs with `gameClock` linked to a running Show
     clock variable (D-060): both kills exact, indicator *Exact* throughout, the clock region matching the variable's
     current value to the displayed unit;
  4. a Designed clock graphic (M5): both kills exact, indicator *Exact* throughout (`checkpointed`);
  5. Basketball ticker on air with 4 items: after the rebuild the indicator reads *Ready, inexact* for the ticker's
     `dwell` timer; the undeclared `probe-timed` fixture (below) behaves the same, its `self` timer counted from `load`;
  6. **expired timed message, promotion immediately after the rebuild (rev 4, review 3 N7).** Data-fed scorebug as in
     case 3, `showMessage {text, autoHideSeconds: 5}`; wait until the live copies have hidden it (+6 s); K1 → exact (the
     promoted standby is `live`, message hidden). The replacement standby replays the journal and re-arms the message
     timer. Its indicator must read *Ready, inexact — Scorebug timed message* (the `message` timer), never *Exact*, and
     must not name the clock. Second K1 **at most 100 ms after the replacement's `Synced`**: warm promotion; the receiver
     may show the expired message again for up to 5 s. The test asserts the On-air flag names the `message` timer before
     and after the kill, that the clock region matches the OES reference to the displayed unit, and that no flag names
     the clock. It fails if the standby claims *Exact* at any time after the rebuild, or if the clock is flagged;
  7. **control for case 6:** the same with `autoHideSeconds: 0`, then `hideMessage` → no timer exposed (the `payloadGt`
     condition is false), indicator *Exact* after the rebuild, the immediate second K1 exact with no flag;
  8. **late join immediately after the rebuild:** in cases 6 and 7, a page opened (a second CEF page in M1, a web output
     in M3) at most 100 ms after the replacement's `Synced`: in case 6 the page carries the `message` flag and no clock
     flag, and may show the message again for up to 5 s; in case 7 it carries no flag and matches the program.
- Recovery-probe fixtures (rev 4: two coded OGraf graphics in `fixtures/recovery-probe/`, reconciling rev 3's
  contradictory `time: none` variant, review 3 N7). Both render the same patches (custom-action counter, data hash,
  step). They differ in one thing:
  - `probe-timed` also renders an internal clock that starts at its `load` (a `setInterval` over `performance.now()`
    deltas). It is the worst case.
  - `probe-static` has no clock: no timer, no rAF loop, no time read. The declaration audit scan confirms this.

  Both are used for every kind K1–K6 with exact expected values. Declaration-path cases after a rebuild:
  1. `probe-static` with a sidecar declaring `time: none` → *Exact*, and the receiver matches the live reference;
  2. `probe-timed`, undeclared → *Ready, inexact* (implicit `self` timer from `load`), flagged with the replay age;
  3. **negative control:** `probe-timed` packaged with a deliberately **false** sidecar declaring `time: none`. The engine
     believes the declaration and reports *Exact*; the test asserts that the receiver's clock patch is behind by the
     replay age, i.e. that a false declaration really produces a wrong Exact claim (R24). It is reported as a passing
     negative control, never counted as an Exact success. It is why the declaration audit is a CI gate.
- **Load frontier edge tests (rev 4, review 3 N8; M5, deterministic).** On a Designed clock graphic (M5-F4's count-down),
  with the periodic checkpoint interval set out of reach by a test-only engine setting so no checkpoint exists:
  1. **death, rebuild or web join before the first checkpoint:** `startClock` at load + 1 s; K1 at + 4 s → exact; the
     replacement standby is rebuilt from the load frontier and its indicator reads *Exact* (`replayed-timed`); second K1
     20 s later → clock exact to the displayed unit, no flag. The same with the standby disabled (cold path) → exact, no
     flag. A web output opened at + 3 s (run in M3, D-031) → no flag and matches the program to the displayed unit. K7
     (engine death) at + 4 s → the supervised restart restores the clock exactly. A second run with the default interval
     puts the second K1 after the first checkpoint, so `replayed-timed` and `checkpointed` copies are both promoted;
  2. **invalid-checkpoint fallback:** a stored checkpoint with a forged `frontierSeq`, and a checkpoint whose
     `v_noplayout_restore` returns 500 (test hook): each is discarded (`checkpoint_discarded` in Health), the instance is
     re-loaded in that page and restored from the older checkpoint or the load frontier; copy `replayed-timed`, exact, no
     on-air flag;
  3. **overlapping pair resolving out of order during a checkpoint request:** a Designed test graphic
     (`fixtures/designed/checkpoint-probe`, built on the runtime library) with a test-only custom action whose resolution
     is held by a latch and which bumps a per-action effect counter drawn in a patch. Dispatch A (`seq` n) and B (n + 1),
     both held; request a checkpoint → `CheckpointDeferred`; release B → still deferred (A pending), and no cut is taken;
     release A → the cut is taken at that boundary with `frontierSeq = n + 1` and `cutTs` after A resolved; then C
     (n + 2). Restore into a fresh page: the counters show A, B and C applied exactly once each (A and B from the state,
     C from the tail). Variant: C dispatched while A is still held → no cut until A, B and C have all resolved,
     `frontierSeq = n + 2`, empty tail. Asserted throughout: no stored checkpoint ever has a `frontierSeq` at or above the
     `seq` of an action that was unresolved at the cut.
- More than 50,000 journal entries on one instance; an `ended` instance; a `stepCount: -1` graphic at a dynamic step; a
  graphic whose `load` takes 1.5 s (no false K3a); poison action (K3b) with quarantine message.
- Static-scene control: a fully static graphic on air for 10 min produces no `PaintStall`, no promotion and no paint-probe
  miss (E-057); a forced GPU stall (S7a's injection) is detected at ≤ 400 ms with rAF both advancing and stopped.
- Late join and reconnect, pixel-compared with the authoritative page after settle (M3, after first air per D-031), plus
  the **web late-join clock test**: start the self-run Basketball clock, open a web output 60 s later → that page's clock
  is short by ≈ 60 s and the web output carries the flag with `L` ≈ 60 s; with the data-fed scorebug and with a Designed
  clock the late-joined page matches the program to the displayed unit and carries no flag; disconnect and reconnect the
  web page 30 s later → new `L` from the reconnect time.
- A Designed graphic (M5) with an internal clock: exact elapsed time on the cold path via its declared checkpoint, including
  a restore whose tail contains `startClock` and `stopClock` after the cut (E-056).

### 2.14 Ordering, authority and results (E-046; review 1 F6)

**Identities.**
- `engineRun`: UUIDv7 per engine process start.
- `inc`: renderer incarnation, a `u64` the engine assigns at every renderer spawn, strictly increasing per channel within an
  engine run; `(engineRun, channel, inc)` names one renderer process. Each renderer also has its `slot` (a/b) and current
  role (active/standby).
- Launch token: 256 random bits per incarnation, passed to the renderer in an environment variable (never argv, never a URL).
  After its program page loads, the renderer hands the token to that page with `Frame::execute_java_script` (present in cef
  156.7.0); the page uses it once, in its registration message, over loopback.
- `(instanceId, generation)` per occupancy (§2.7); `seq` per channel action; `revision` per channel state change.

**Registration.** A page's first message is `Register{channel, role, hostVersion, lastSeq?, inc?, token?}`.
- `role: program` is accepted only if the connection is from loopback, `inc` is the current incarnation of a live renderer of
  that channel, the token matches that incarnation (constant-time compare), and no other page holds that incarnation's
  program registration. Otherwise the socket closes with 4403 and the source address is logged. A role string never grants
  authority; a public browser asking for `program` is refused, not silently downgraded, so the mistake is visible.
- A page of a superseded incarnation (an old renderer reconnecting after it was replaced) is refused with 4410
  "superseded"; if that renderer process is still alive the engine kills it.
- Mirror roles (`web-*`, `preview`, `editor`) register without a token, subject to the user's access scope (§2.12).

**Authority.** Exactly one page per channel is authoritative: the program page of the renderer the engine last made active.
At promotion the engine records a barrier `B` = the last `seq` dispatched. Results for `seq ≤ B` that the old active never
delivered are taken from the new active (it executed the same actions live); results from a superseded incarnation that
arrive later are logged and dropped.

**Result commit.** OGraf allows overlapping calls, so results may resolve out of order (play #1 after play #2). Per instance
the engine commits results **in `seq` order**: the result for `seq n` updates engine state (`currentStep`, phase) only
after every earlier dispatched action on that instance has committed or timed out. An API caller still gets its own action's
result as soon as it arrives; only the state update is ordered. A result for an `(instanceId, generation)` that no longer
exists is logged and discarded; it can never recreate or change an instance. Replay results (cold restore, late join) never
commit; they are only compared with the journal (`replay_divergence`).

**Snapshot-to-live handoff.** Registration is handled inside the channel actor, which is single-threaded, so it is atomic
with respect to new actions: the actor takes the snapshot at revision `R` with last `seq` `S` and subscribes the connection to
the live stream from `S + 1` in the same step. The page applies the snapshot, buffering live actions that arrive meanwhile,
then applies them in `seq` order (with `skipAnimation: true` if their `ts` is more than 500 ms old by then), and sends
`Synced{seq}`. Pages ignore any `seq` they have already applied. No action accepted during a replay is lost or executed
twice.

**Tests (M4 / M3; D-031):** reversed result completion with a fake graphic; a late result after `dispose`; an old page
reconnecting after its renderer was replaced; a non-loopback and a token-less loopback `program` registration attempt;
200 actions/s fired during a snapshot replay, after which each page's applied-`seq` list equals the journal; promotion
with actions in flight. These concern renderer program pages and standby rebuilds, which are on air from first air, so
they run against CEF pages **by M4** at the latest. The same tests with web-output pages as the mirrors (a web page's
late result, reconnect and snapshot replay) run in M3, unchanged.

---

## 3. Crates and tools, pinned (verified 2026-11-26)

"Verified" means: crates.io API (version, date, licence, MSRV) **and** the named API was read in that exact published
source. Pins go in `[workspace.dependencies]`; `Cargo.lock` is committed; `cef` is pinned with `=`.

| Crate | Pin | Licence | Used by | Verified / notes |
|---|---|---|---|---|
| `cef` | `=156.7.0+156.0.31` (2026-11-19) | Apache-2.0 OR MIT | renderer | Read in crate source: `WindowInfo.{windowless_rendering_enabled, shared_texture_enabled, external_begin_frame_enabled}`, `BrowserSettings.{windowless_frame_rate, background_color}`, `Settings.{external_message_pump, multi_threaded_message_loop, root_cache_path}`, `BrowserHost::send_external_begin_frame`, `set_windowless_frame_rate`, `set_audio_muted`, `RenderHandler::on_paint(…, buffer: *const u8, width, height)`, `on_accelerated_paint`, `RequestHandler::on_render_process_terminated`, `DisplayHandler::on_console_message`, `execute_process`, `initialize`, `do_message_loop_work`, `post_task`. Default features `sandbox, build-util, resources`; `accelerated_osr` stays off (E-005). Depends on `cef-dll-sys ^156.7.0`; Cargo.lock holds it at 156.7.0+156.0.31. |
| `export-cef-dir` | `156.7.0+156.0.31` | Apache-2.0 OR MIT | xtask, CI | Same release train; fills `CEF_PATH`. `bundle-cef-app` is a bin inside `cef` (feature `build-util`). |
| `grafton-ndi` | `3.0.0` (2026-11-19), MSRV 1.88 | Apache-2.0 AND MIT | ndi | Read: `Ndi::new()`, runtime search order (exe dir → absolute `NDI_RUNTIME_DIR_V6` → platform search; relative paths refused), `SenderOptions::new(..).clock_video(bool)`, `Sender::{send_video, submit_video, submit_video_copy, reclaim_video, flush_video, connection_count, tally}`, `BorrowedVideoFrame::builder(buf, w, h, PixelFormat::Bgra).line_stride_bytes().frame_rate().timecode().metadata()`, `Timecode::from_ticks`, `FrameRate::new(num, den)`, `PixelFormat::{Bgra, Bgrx}`, `Receiver`/`ReceiverOptions` (loopback test). README: no SDK needed at build time on Win/macOS/Linux; no default features (enable none, except `tokio` if the receiver test needs it). |
| `tauri` | `2.12.7` (2026-11-18), MSRV 1.90 | Apache-2.0 OR MIT | app | `tauri-build 2.7.6`; plugins `tauri-plugin-single-instance 2.5.5` (2.x line; its newest tag is 3.0 alpha, not used). Global shortcuts are **not** used: hotkeys work only when the window has focus, which is what Stream Deck keystroke mode expects. |
| `axum` | `0.8.9`, features `ws, macros, json, query, multipart` | MIT | core | ws feature present at 0.8.9 (pulls tokio-tungstenite 0.29); tower 0.5. |
| `tower-http` | `0.7.1` | MIT | core | `fs` (ServeDir), `trace`, `limit`. Depends on tower ^0.5 like axum 0.8.9. |
| `utoipa` / `utoipa-axum` / `utoipa-scalar` | `6.0.0` / `0.3.0` / `0.4.0`, MSRV 1.88 | MIT OR Apache-2.0 | core | utoipa-axum 0.3.0 depends on axum ^0.8.4. Serves `/api/docs`. |
| `tokio` | `1.54.1` | MIT | core, renderer ipc, datasource | `rt-multi-thread, net, time, sync, macros, fs, signal`. |
| `tokio-util` | `0.7.20` | MIT | datasource | `codec` framing. |
| `interprocess` | `2.4.10` (2026-11-25), feature `tokio` | 0BSD OR Apache-2.0 | proto/core/renderer | `local_socket` with `GenericNamespaced` / `GenericFilePath` names, `ListenerOptions`; named pipes on Windows, UDS elsewhere. |
| `postcard` | `1.2.0` | MIT OR Apache-2.0 | proto | IPC message encoding (E-012). |
| `serde` / `serde_json` | `1.0.230` / `1.0.157` | MIT OR Apache-2.0 | all | |
| `jsonschema` | `0.63.2`, **`default-features = false`, features `resolve-file`** | MIT | core | Defaults pull `resolve-http` (reqwest + rustls); off so manifest validation never touches the network (E-024). |
| `zip` | `9.8.2` | MIT | core | Package import (`enclosed_name`). |
| `directories` | `6.0.0` | MIT OR Apache-2.0 | core | |
| `tracing` / `tracing-subscriber` / `tracing-appender` | `0.1.44` / `0.3.23` / `0.2.5` | MIT | all | |
| `thiserror` / `anyhow` | `2.0.21` / `1.0.105` | MIT OR Apache-2.0 | all (`anyhow` only in bins) | |
| `uuid` | `1.29.3`, `v7, serde` | Apache-2.0 OR MIT | core | |
| `fast_image_resize` | `6.2.0`, MSRV 1.87 | MIT OR Apache-2.0 | pixels | Monitor downscale. |
| `jpeg-encoder` | `0.7.1`, feature `simd` | (MIT OR Apache-2.0) AND IJG | pixels | Pure Rust, no C toolchain (E-030). The IJG licence needs the "based in part on the work of the Independent JPEG Group" line in About and docs. |
| `png` | `0.18.1` | MIT OR Apache-2.0 | renderer (PNG dump), tests (goldens) | |
| `serialport` | `4.10.1` | **MPL-2.0** | datasource (through tokio-serial) | File-level copyleft, used unmodified: compatible with an Apache/MIT product (E-031). Linux needs `libudev` at build (CI installs `libudev-dev`). |
| `tokio-serial` | `5.5.0` | MIT | datasource | serialport ^4. |
| `daktronics-allsport-5000` | not a v1 dependency (D-011) | MIT | — | Checked for the later Daktronics plug-in: 0.5.0 (2025-02-01) has `SerialRTDCodec` (tokio-util `Decoder`, SYN 0x16 / ETB 0x17), `Packet`, `RTDState::update_from_packet`, per-sport field modules; **0 tests, checksum skipped** ("don't know the hash algorithm"). If used later: field tables only, own framing, capture-gated (E-023). |
| `socket2` | `0.6.5` | MIT OR Apache-2.0 | datasource | UDP multicast join, SO_REUSEADDR, TCP keep-alive. |
| `sysinfo` | `0.40.4`, MSRV 1.95 | MIT | core | Renderer memory for Health. |
| `insta` | `1.49.0` (dev) | Apache-2.0 | tests | Snapshot tests of API JSON and decoder timelines. |
| `libloading` | `0.9.1` (transitive via cef) | ISC | — | Not used directly (grafton-ndi owns NDI loading). |
| `iceoryx2` | `0.10.1` (2026-11-20), MSRV 1.89 | MIT OR Apache-2.0 | frames (renderer → output paint rings, E-042) | **Version-checked only** (crates.io: version, date, licence, MSRV, rev 2). Its API (publish-subscribe service, loaned samples, overflow behaviour, cleanup of a dead publisher's resources) has **not** been read in source yet; that is M1 task 4 and spike S8, before any code depends on it. |
| `memmap2` | `0.9.12` (2026-10-21), MSRV 1.65 | MIT OR Apache-2.0 | frames (fallback only) | Version-checked only. Fallback if S8 rejects iceoryx2: our own ring over a platform shared-memory object (`shm_open` on Unix, a pagefile-backed `CreateFileMappingW` section on Windows) mapped with memmap2. |

Not used, on purpose: `turbojpeg` (C dependency, E-030), `tauri-runtime-cef` 3.0.0-alpha.7 (alpha, pins cef 154.5.0 against
our 156, and cef-dll-sys `links` forbids two versions in one graph, E-003), `ndi-sdk-sys` (GPL-3.0, no macOS), `ndi-sdk` (no
send/receive). Rev 1 listed iceoryx2/memmap2 here; rev 2 moves full-rate frames between processes (E-040, E-042).

Also read in the cef 156.7.0 source for rev 2: `Frame::execute_java_script` (launch-token hand-off, §2.14),
`BrowserHost::execute_dev_tools_method` and `add_dev_tools_message_observer` (S9 only), `BrowserHost::set_windowless_frame_rate`
(standby rate switch), `RequestHandler::on_render_process_terminated` (K2).

Toolchain and tools: Rust **1.100.0** (current stable, 2026-11-09), edition 2024 (MSRV floor set by sysinfo 1.95 and tauri
1.90). `cargo-deny` 0.22.1. `osv-scanner` (brew) before release PRs (rail 5).

JavaScript (pinned exactly in `web/package-lock.json`, `npm ci` only): `svelte` 5.59.2, `@sveltejs/vite-plugin-svelte`
7.3.2, `vite` 8.4.0, `svelte-check` 4.7.8, **`typescript` 6.0.3** (svelte-check 4.7.8's peer range is `^5 || ^6`, so TS 7.0.2
is not used yet), `@tauri-apps/api` 2.12.5, `@tauri-apps/cli` 2.12.6, `vitest` 5.1.2, `ograf` 1.2.1 (types). Node 24 LTS.

OGraf: spec + JSON schemas + examples vendored from `github.com/ebu/ograf` at `945f8bbcbcba262377544871dd4af62e54de5177`
(2026-11-26, no tags exist upstream; repo MIT). `third_party/ograf/README.md` records the commit and how to re-vendor.

Renovate (or Dependabot) proposes bumps weekly; `cef` bumps are their own PR, which must re-run S1 and the pixel tests.

---

## 4. IPC design

### 4.1 Links

| Link | Transport | Encoding | Direction / content | Rate |
|---|---|---|---|---|
| app ↔ engine | HTTP/1.1 + WebSocket, 127.0.0.1 | JSON | REST calls; `/ws/events`; monitor JPEGs over `/ws/monitor/<ch>/<program\|preview>` (binary) | events as they happen; monitors ≈15 fps |
| engine ↔ output process **control** | `interprocess` local socket (named pipe / UDS), one per channel | `u32` LE length + postcard, max 1 MiB, versioned | down: `Configure`, `Activate{inc}`, `TestPattern`, `Shutdown`, `Ping`; up: `Hello{epoch}`, `Pong`, `Health`, `Event`, `MonitorFrame` (program) | heartbeat 100 ms; health 1 Hz |
| engine ↔ renderer **control** | local socket, one per renderer (two per channel) | same | down: `Configure`, `Role{active\|standby}`, `Reload`, `Shutdown`, `Ping`; up: `Hello`, `Pong{ui_latency_us}`, `Health`, `Event`, `MonitorFrame` (preview, standby only) | heartbeat 100 ms; health 1 Hz |
| renderer → output process **paints** | shared-memory paint ring per renderer (E-042; iceoryx2, S8) | raw BGRA + `PaintHeader{inc, paint_seq, painted_at_mono_ns, w, h, stride}` | full-rate paints (active), every 6th slot (standby) | up to 497 MB/s per 1080p59.94 channel, no extra copy (§2.4) |
| engine ↔ pages (CEF program/preview, web outputs, editor) | WebSocket `/ws/host/<ch>` | JSON | down: `Snapshot`, `Action`, `TimeSync`; up: `Register`, `Result`, `Beat`, `Synced`, `PageError` | per action; beats 10 Hz |
| engine ↔ external controllers | HTTP + `/ws/events` + RossTalk-compatible TCP 7788 (off by default) | JSON (RossTalk text) | | |

Monitor JPEGs (≈ 0.3 MB/s per monitor; program from the output process, preview from the standby renderer) travel on a
**second, monitor-only local socket** per process with credits (2 credits, newest wins), so a burst of monitor frames can
never delay a heartbeat; the engine relays one frame in flight per WS client, because browser WebSockets have no receive
backpressure. (`MonitorFrame` in the table above means that second socket.)

### 4.2 Engine ↔ output process and renderer protocol
- **Spawn order per channel:** output process first (`noplayout-output --channel <id>`, env `NOPLAYOUT_IPC_NAME`,
  `NOPLAYOUT_IPC_TOKEN`). Its `Hello{proto, version, pid, token, epoch{mono_ns, utc_100ns}}` fixes the channel clock epoch.
  Then both renderers (`noplayout-renderer --channel <id> --slot a|b`, env `NOPLAYOUT_IPC_NAME`, `NOPLAYOUT_IPC_TOKEN`,
  `NOPLAYOUT_HOST_URL`, `NOPLAYOUT_LAUNCH_TOKEN`, `NOPLAYOUT_INC`), each answering `Hello{proto, renderer_version,
  cef_version, pid, token}` within 10 s. A protocol mismatch is a hard error with a plain message (mixed install). The
  first renderer to report its program page `Synced` becomes active; the other becomes standby.
- **Configure** (idempotent): output process `format{w, h, num, den}`, `ndi{senders[{name, kind: fillAlpha|fill|key}],
  fillType}`, `monitor{w: 480, h: 270, quality: 80, every_n}`, `rings{a, b}`; renderer `format`, `epoch`, `drive: A|B`,
  `ring` name, `pages{program_url, preview_url?}`.
- **Heartbeat:** both directions `Ping{seq}` every 100 ms. Renderer `Pong` carries `ui_latency_us` (a task posted to the CEF
  UI thread), `last_paint_seq`; output `Pong` carries `last_slot_k`, per-sender `last_submit_k` and in-flight age. Missing
  Pongs for 500 ms, or UI latency > 500 ms, are failure kinds K4/K6 (§2.13.1).
- **Health (1 Hz):** output: `slots`, `slots_skipped`, `held` (no newer paint), `held_failover`, `superseded`, `pacer_late_us
  p99`, `convert_ms_p50/p99`, per sender `submit_ms_p99`, `submit_blocked`, `pair_partial` (§5.4), `connection_count`;
  renderer: `paints`, `ring_overwrites`, `rss_bytes`.
- **Events:** `NdiRuntimeMissing{searched}`, `SenderStall{name, age_ms}`, `SenderRecreated{name}`, `PaintStall`,
  `PageTerminated{reason}`, `ConsoleError{text}`, `CefInitFailed{reason}`, `ReplicaDiverged{instanceId}`.
- **Orphan rule:** a renderer or output process whose control socket closes exits after 3 s (the output holds the last frame
  meanwhile).

### 4.3 Host protocol (pages; E-047, review 1 F11)

**Server timestamps.** Every `Action` and every journal entry in a `Snapshot` carries
`ts: {utcUs: i64, mono: {run: engineRun, us: u64}, slot?: {k: u64, epoch: <channel epoch id>}}`:
- `utcUs`: the engine's UTC time in microseconds since the Unix epoch, taken from one engine `TimeSource` that reads UTC once at
  engine start and advances it with the monotonic clock, so it never steps backwards within an engine run even if the system
  clock is adjusted (NTP slew or step). Its offset from the system clock is reported in Health.
- `mono.us`: engine monotonic microseconds since `engineRun` started; the unambiguous ordering clock.
- `slot.k`: the channel's output slot whose deadline is the next one after the action was issued, in the output process's
  clock domain (§5.1), which ties the action to NDI timecode `tc(k)`.

The timestamps are **informational, not scheduling**: pages execute actions on receipt, in `seq` order; no page waits for a
timestamp, and independent browsers are still not frame-locked (IDEA §4.2). They are used for: the journal and cold restore
(the `ts` deltas feed declared checkpoints, §2.13.4, and the S9 attempt); the handoff rule that applies stale buffered actions
with `skipAnimation` (§2.14); diagnostics ("action reached the web page 180 ms after the engine issued it"); and the operator
flags that need elapsed times ("startClock 1 min 12 s ago").

**Messages.**
- Up `Register{channel, role, hostVersion, lastSeq?, inc?, token?}` (§2.14) → down `Snapshot{revision, lastSeq, serverNow:
  ts, layers: [{layer, instanceId, generation, graphicUrl, dataAtLoad, renderCharacteristics, journal: [{seq, ts, method,
  params, quarantined?}], checkpoint?}], cued?, flags: [...]}`, then `Action{revision, seq, ts, instanceId, generation,
  method, params}` in `seq` order.
- Down `TimeSync{serverNow: ts}` every 5 s and on request; the page estimates its clock offset from the round trip and
  reports `lagMs` (receipt time − `ts`) in its `Beat`, so Health can show per-page lag.
- Up `Result{seq, instanceId, generation, statusCode, statusMessage?, currentStep?, payload?}`, `Beat{n, rafCount, lagMs,
  lastAppliedSeq, acceptedSeq?, outstanding?}` every 100 ms (the last two together or not at all, ADR 0079: the
  contiguous accepted `seq` and the ≤ 16 seqs still running; the engine treats an inconsistent pair as neither),
  `Synced{seq}`, `PageError{text}`.
- Rev 3 (E-052, E-056): down `Checkpoint{instanceId, generation}` (authoritative page only) → up
  `CheckpointResult{instanceId, generation, frontierSeq, cutTs, state}` or `CheckpointDeferred{instanceId}` (not quiescent).
  A `Snapshot` layer carries `checkpoint?: {state, frontierSeq, cutTs}` and only the journal tail after it; tail and replay
  entries keep their original `ts` and are delivered with `replay: true`. The engine, not the page, records each page's
  fidelity per instance (`live` / `checkpointed` / `replayed-timed` / `replayed`) from how it fed that page, so a page
  cannot claim exactness. Rev 4 (E-059): each `Snapshot` layer also carries `loadTs` (the `ts` of the instance's original
  `load`), so a load-frontier restore replays `load` with its original time; a checkpoint-declaring layer with no valid
  checkpoint carries its whole journal.
  `ograf-host.js` exposes `serverNow()` (the page's server-time estimate from `TimeSync`) to graphics that ask for it via
  the `v_noplayout` runtime library (in other OGraf hosts that library falls back to `performance.now()` and receipt time).
- Results from non-authoritative pages are never committed. A disagreement with the authoritative page (program says step 2,
  a web page says step 1) is counted as `mirror_divergence` in Health.

**Tests (M5 / M3; D-031):** every `Action` a browser page receives has `ts` with `utcUs` and `mono.us` non-decreasing in
`seq` order; a system clock step on the test machine does not make `utcUs` go backwards; a late-joining page's `Snapshot`
carries the original `ts` of each journal entry and a `serverNow`; `lagMs` appears in Health for a page throttled by the
test. M5's Designed time model and checkpoints depend on `ts`, `TimeSync` and `serverNow()` (§2.13.4), so these tests run
against CEF pages (program, standby rebuild, editor preview) **by M5** at the latest; their web-output versions run in
M3, unchanged.

---

## 5. Frame pacing (E-006, E-048, E-049)

One clock per channel, **in the output process**, in integer arithmetic. The engine never paces frames. Renderers in mode A
compute the same deadlines from the same epoch to time their begin-frames; they never decide what goes to air.

### 5.1 Clock
1. **Rate:** `num/den` from the format (60000/1001, 50/1, 30000/1001, 25/1). `T_k = epoch_mono + floor(k · den · 10⁹ /
   num)` ns, computed from `k` every time in `u128` (never `+= 16.683 ms`; `u64` overflows after about 213 days at 59.94).
   `epoch_mono` is taken when the output process starts; `U0` = UTC at that moment in 100 ns units. Both go to the engine in
   `Hello` and from there to both renderers. The monotonic clocks used (`mach_absolute_time`, `CLOCK_MONOTONIC`, QPC) are
   system-wide on each OS, so every process on the machine computes the same `T_k`.
2. **Sleeping:** an absolute deadline minus 0.5 ms with the OS's precise timer (macOS `mach_wait_until`, Linux
   `clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME)`, Windows high-resolution waitable timer
   `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`), then spin to `T_k`. Pacer, sender and begin-frame threads run at elevated
   priority (macOS QoS user-interactive, Windows `THREAD_PRIORITY_TIME_CRITICAL`, Linux `SCHED_FIFO` only if permitted,
   otherwise nice).
3. **Timecode:** `tc(k) = U0 + floor(k · den · 10⁷ / num)` (100 ns units), written explicitly on FILL and KEY. Never
   `Timecode::SYNTHESIZE`, so NDI's synthesizer drift (fixed in 6.4) is irrelevant. `clock_video(false)` on every sender: the
   channel clock is the only pacing authority. A respawned output process (K6) starts a new epoch; the timecode jump is
   logged as an event.

### 5.2 Drive modes
- **Mode A, external begin-frame (preferred):** `external_begin_frame_enabled = 1`. The active renderer posts
  `send_external_begin_frame` at `T_k − lead` for every `k` (lead = one frame to start, tuned by S1); the standby at every
  6th `k`. CEF #4311 (open, last updated 2026-10-23) says external begin-frames carry `Now()`, no deadline and a fixed 60 Hz
  interval, and that a tick arriving while one is pending is dropped. At 59.94 the interval is 0.1 % off, which is harmless.
  At 50/25 it is 20 % off, which can affect CSS/rAF timing, so the 50 Hz formats get their own S1 runs.
- **Mode B, free-running (floor):** `windowless_frame_rate = ceil(fps)` (60 for 59.94, 50, 30 for 29.97, 25). CEF paints at
  its own pace into the ring and the pacer samples (§5.3). At 59.94 and 29.97 this is a **declared rate conversion**
  (CEF 60 → 59.94): one source frame in every 1,000 is not shown, by design. That is not a drop of an output frame, and it is
  reported separately from loss (§5.5).

### 5.3 Paint selection, identity and ring ownership (review 1 F7)
- **Identity.** A paint is named by `(inc, paint_seq)` and stamped `painted_at` (§2.4). An output slot is named by `k` and
  `tc(k)`. The two are independent; the output frame records which paint it carried (`k ↔ paint`), but nothing infers which
  begin-frame produced a paint. Rev 1's "the paint that results is tagged k+1" and "tag it with the requesting tick" are both
  withdrawn.
- **Selection at `T_k`:** the pacer takes the newest `READY` paint of the active ring with `painted_at ≤ T_k − guard`
  (guard 1 ms). In mode A that is normally the paint from the begin-frame posted at `T_k − lead`. In mode B the cut-off
  is phase-locked instead of fixed (M2, ADR 0086, replacing the M1 post-skip hysteresis): the pacer tracks the phase at
  which paints arrive relative to the slot grid and puts the cut-off half a source period away from it, never later than
  `T_k − guard`, so jitter near the boundary cannot flap and a rate conversion's drift gives exactly one skip per wrap
  (one per 1000 slots at 60 → 59.94), not a repeat/skip flutter. S1 validates the selector against the thresholds in §5.5.
- **If no newer paint exists,** the previous snapshot is resent with the new `tc(k)` (`held`; legitimate for a static
  graphic, and acceptance uses the moving oracle fixture so it can tell). If several paints arrived, the newest is sent
  (`superseded += gap`). If the pacer itself wakes after `T_k + period/2`, it skips the slot (`slots_skipped`, shown as
  "Dropped") rather than bursting.
- **Ring (4 slots per renderer, E-042).** Each slot has a header `{state: FREE|WRITING|READY|READING, inc, paint_seq,
  painted_at}`, changed only by atomic compare-and-swap. Writer (`on_paint`): `FREE → WRITING`, copy, header, `→ READY`
  (release). If no slot is FREE it reclaims the **oldest READY** slot (`ring_overwrites++`), **never a READING one**. Reader
  (pacer): chosen slot `READY → READING`, convert into its own buffers, `→ FREE`; every older `READY` slot `→ FREE`. The
  reader holds at most one slot, so the writer never blocks and never waits on the output process. A writer that dies mid-copy
  leaves a `WRITING` slot the reader ignores; the dead incarnation's ring is discarded. A respawned output process resets any
  `READING` slot to `FREE` (it is the only reader).

### 5.4 Senders, pairing, backpressure, progress (review 1 F7)
- The pacer converts the chosen paint **once** into an immutable snapshot `S_k = {k, tc(k), paint, FILL buffer, KEY buffer}`
  (or one Fill+Alpha buffer). FILL and KEY of the same `k` always come from the same paint and carry the same `tc(k)`.
- Each sender thread owns 3 `VideoFrame`s (one inside the SDK, one queued, one being filled); `submit_video` returns the
  displaced one. Each sender has a one-deep queue, newest wins. If a sender is still inside `submit_video` when `S_{k+1}`
  arrives, `S_k` is dropped from that sender only (`submit_blocked++`), and if that leaves a slot with only one plane sent,
  `pair_partial++`. The pacer never calls the SDK, so a blocked sender cannot delay the clock or the other plane.
- **What is and is not guaranteed.** Software pairing is guaranteed and tested: identical `tc(k)` and identical source paint
  on FILL and KEY. Simultaneous presentation at independent receivers is **not** guaranteed by noPlayout; the receiver or
  switcher pairs by timecode or by arrival. The UI's Separate Fill & Key hint says so.
- **Progress monitor** (10 Hz): per sender, time since `submit` was entered without returning, and `k − last_submit_k`;
  pacer lateness; ring staleness; the active ring's paint-probe header (K2g, E-057). These are separate from the control
  heartbeat, so a process that answers Pings while a sender is stuck is still caught.
- **Slow and stuck senders (E-055; review 2 N4).** Rev 2's "recreate the sender at 2 s" had no executable path: while a
  sender thread is inside `submit_video` (the SDK's async video send) it owns the grafton-ndi `Sender` and the frame the SDK holds, Rust
  cannot cancel a thread blocked in a foreign call, and nothing else may touch that `Sender`. Rev 3 separates two cases:
  - **Slow** (`SenderStall`, in flight 250 ms – 2 s). Nothing is recreated. The thread keeps ownership; the pacer keeps
    replacing that sender's one-deep queue with the newest snapshot (`submit_blocked++`, `pair_partial++` for the slots it
    misses); the other plane is untouched. When the call returns, the thread sends the newest snapshot and carries on.
    Health shows "FILL sender slow (n frames missed)".
  - **Stuck** (`SenderStuck`, in flight ≥ 2 s). The output process tells the engine and stops reporting itself healthy;
    the engine **recycles the output process** (kill the process tree, respawn, exactly the K6 path). Process exit is the
    only termination the OS guarantees for a thread stuck inside the SDK, and it frees the `Sender`, its frames, the SDK's
    internal state and the NDI source names in one step. The renderers and their rings are untouched, so the new output
    process resumes from the newest paint.
  - **Why not a quarantine thread.** Detaching the stuck thread and creating a second `Sender` under the same name inside
    the same process keeps the stuck thread's frame buffers and SDK state alive for the life of the process, and whether
    the SDK lets a second sender of the same name start while the first is wedged (or whether the wedge is an SDK-internal
    lock the second sender would hit too) is not documented. S7b tries it once, as information only; the design does not
    depend on it.
  - **Cost (stated, not hidden).** A recycle drops **both** planes, not just the stuck one: receivers lose the NDI source
    and must rediscover and reconnect, est. 1–3 s at the receiver (measured in S7b), on top of the ≥ 2 s the stuck plane
    was already missing. The new process starts a new timecode epoch (§5.1, logged). On-air strip: "NDI output restarted:
    a sender stopped responding". Loop guard: a second `SenderStuck` within 60 s of a recycle backs off (5 s, 15 s, 30 s);
    after 3 recycles in 5 min the channel goes red and recycling continues every 60 s, because a dead output is worse than
    one that keeps trying. K5's outage is reported separately from the renderer recovery budget (it is an output failure,
    not a renderer one).
  - **Tests.** In M1, `DumpSink` runs through the same per-plane sender threads and queues, and its `fault-inject` can
    block `submit` for a set time: 300 ms (slow; injection 8) and 3 s (stuck; the output process must be recycled by the
    engine and the dump resumes with a new epoch). In M2 the same two cases are injected into `NdiSink` by blocking
    the sender thread before the SDK call (S7b), and the receiver measures the outage and reconnect time.

### 5.5 Acceptance oracle (receiver side; review 1 F4)
**The fixture.** `fixtures/frame-oracle` is a coded OGraf graphic. In each `requestAnimationFrame` callback it increments a
counter `n` and records `s` = that callback's rAF timestamp in whole microseconds (**source domain**: the page's own frame
times, not output periods). It draws two opaque patches (top-left A, bottom-right B), each encoding `n` (24 bits) and `s`
(40 bits, wraps after ≈ 12.7 days) with a parity bit, in 16 × 16 px black/white cells; a third patch encodes `n` **in alpha
only** (cells α = 255 or 0), so it appears in the KEY plane and in the alpha of Fill+Alpha; plus the 16-step alpha ramp and
a moving box. Cells this large survive NDI's compression. (Rev 2's `m = round((t − t0)/P)` with `P` the *output* period is
withdrawn: under a 60 → 59.94 conversion it changes by 2 at every skip and by 0 at a phase step, so an ideal run shows 20
`Δm ≠ 1` events per 10,000 frames against a bound of 11. Review 2 N2; reproduced by the model below.)

**The decoder** (`noplayout-oracle`) reads **pixels only**: it never reads noPlayout's metadata, counters or logs. It runs in a
separate receiver process (grafton-ndi `Receiver`) and, in M1, on the output process's paint dumps. Per received frame `j`
it reports: `Δn` (from A), tear (A ≠ B), key/alpha mismatch (alpha-patch `n` ≠ A's `n`), timecode step (`tc_j −
tc_{j−1}` ≠ one period ±1 tick), FILL/KEY timecode inequality for the same `n`, arrival gaps > 2 periods, unreadable patches
(parity), KEY luminance vs the ramp's nominal alpha (±1 LSB for a ≥ 16), and two **time-base checks in the source domain**:
- **Source period** `P̂_src` = the median of `Δs/Δn` over the run (`Δn ≥ 1`). Reported; it must lie within 0.5 % of the
  nominal source period: the output period in mode A, `1/ceil(fps)` in mode B (1/60 s at 59.94, 1/30 s at 29.97).
- **Step check.** For every `Δn ≥ 1`: `|Δs − Δn · P̂_src| ≤ P̂_src / 4`. A time base that freezes, jumps or runs at the wrong
  rate while `n` advances fails here (`step_errors`).
- **Lag band.** `lag_j = tc_j − s_j` (both in µs, constant offset irrelevant: the page clock and the output clock both run
  from the machine's monotonic clock). After warm-up, `band = max(lag) − min(lag)` must be ≤ `P̂_src + P̂_src / 4`. A
  correct selector always shows the newest paint, so the lag moves inside one source period; a selector that sends an old
  paint, or holds one too long, widens the band (`lag_band_ms`). Mode A: the band must be ≤ `P_out / 4` (4.2 ms at 59.94),
  because every slot carries the paint of its own begin-frame.

Model check (rev 3, `~/OrgWork/projects/noplayout/design/oracle_model.py`, exact rational arithmetic, 10,000 frames after
120 warm-up, source phases 0, ¼, ½, ¾ and 0.999 of a period, selector "newest paint with `painted_at ≤ T_k − 1 ms`", 2 ms
paint latency):

| Case | Skips | Repeats | Step errors | (of which Δs ≤ 0) | Lag band | Rev 2 `Δm ≠ 1` |
|---|---|---|---|---|---|---|
| Mode A, 59.94 (one paint per slot) | 0 | 0 | 0 | 0 | ≈ 0 ms | 0 |
| Mode B, 59.94 from 60 Hz | 10 | 0 | 0 | 0 | 16.67 ms (= `P_src`, bound 20.8) | **20** |
| Mode B, 29.97 from 30 Hz | 10 | 0 | 0 | 0 | 33.33 ms (bound 41.7) | **20** |
| Mode B, 50 and 25 (rates matched) | 0 | 0 | 0 | 0 | 0 ms | 0 |
| Mutation: time base frozen 10 frames (B 59.94) | 10 | 0 | **10** | 9 | **165.8 ms** (fail) | 29 |
| Mutation: one repeated paint (B 59.94) | 11 | **1** | 0 | 0 | **32.3 ms** (fail) | 20 |

Every phase gave the same result; `P̂_src` (median, as specified) matched the nominal period in every case. Rev 4 (review
3 N9): each violating transition is counted once; the "Δs ≤ 0" column is a separate diagnostic, a subset of the step errors
here, not an extra count (rev 3 added the two and reported 19 for the freeze). No threshold changed and both mutations
still fail. Model and output: `oracle_model.py`, `oracle_out.rev4.txt` (rev 3's kept as `oracle_model.rev3.py`). This
checks the oracle's arithmetic and thresholds, not CEF. S1a/S1b measure real rAF and
paint jitter; if a correct run needs more room, the step tolerance and the band's margin over one source period may be
widened to the measured jitter (recorded in the ADR), never past a band of 1.5 · `P̂_src`, so a held or stale paint still fails.

**Thresholds** (per run; `N` = output frames after a declared 120-frame warm-up):

| Mode / rate | Repeats (Δn = 0) | Skips (Δn ≥ 2) | Backwards (Δn < 0) | Tears | Key/alpha mismatch | Timecode errors | Step errors | Lag band | Unreadable |
|---|---|---|---|---|---|---|---|---|---|
| A, all eight formats | 0 | 0 | 0 | 0 | 0 | 0 | 0 | ≤ `P_out`/4 | 0 |
| B, 59.94 / 29.97 (declared 1000:1001 conversion) | 0 | ≤ ⌈N/1000⌉ + 1, each exactly Δn = 2, ≥ 900 frames apart | 0 | 0 | 0 | 0 | 0 | ≤ 1.25 · `P̂_src` | 0 |
| B, 50 / 25 (rates matched) | 0 | 0 | 0 | 0 | 0 | 0 | 0 | ≤ 1.25 · `P̂_src` | 0 |

Output-side counters must agree with the oracle (`slots_skipped = 0`, `pair_partial = 0` on reference hardware with healthy
receivers); a disagreement between them fails the run, because one of the two is wrong.

**Injected faults must fail.** A test build of the output process has a `fault-inject` feature. Each injection must trip
exactly its intended detector and make the run fail: (1) resend the previous snapshot once (repeat, lag band); (2) skip one
source paint (skip); (3) send a paint three paints old (backwards); (4) send KEY from the previous paint (key mismatch); (5)
write half a frame from the next paint (tear); (6) bump one `tc` by a period (timecode); (7) freeze the fixture's time base
for 10 frames while `n` still advances (step errors, lag band); (8) block one plane's sender thread in `submit` for 300 ms
(`SenderStall`, `pair_partial`, the other plane unaffected). All eight run in CI on the paint-dump path from M1, where the
sinks are `DumpSink`s behind the same per-plane sender threads and queues (§2.4a), so injection 8 exercises the real thread,
queue and monitor; in M2 they run again with `NdiSink` at a receiver. The stuck case (3 s block → output-process recycle,
§5.4) is a recovery test, not an oracle row.

**What each mode may claim.** Mode A passing the A row: "no dropped or repeated frames". Mode B at 59.94/29.97 passing its
row: "output frames continuous; source rendered at 60 Hz and rate-converted, one source frame in 1,000 not shown". Mode B
is never reported as zero-drop at those rates. IDEA's soak bar ("drop no frames") is read as the **A row**. Caleb decided Q3
(D-015, option b): an OS that only passes in mode B has its 59.94/29.97 formats marked *partial* for the zero-drop soak
claim (still usable) until CEF #4311 is fixed, decided per OS after S1b.

### 5.6 Choosing the mode, and when (review 1 F10)
- **S1a, M1, paint level (provisional).** The real output-process clock and selector (no NDI yet) consume the real ring; the
  oracle decodes the selected paints. A and B, per OS, at 59.94 and 50, 10 minutes each. Result: a *provisional* per-OS mode,
  recorded as such in STATUS.md and the ADR draft. Nothing is called receiver-proven.
- **S1b, M2, receiver level (final).** The same runs through NDI to a receiver process, plus all eight formats for 10 minutes
  each in the chosen mode. Ship A on every OS where it passes the A row, B where only B passes its row, and record the choice
  in the final ADR. Switchable in Advanced diagnostics (not in the operator UI). If CEF ships timed begin-frames (#4311's
  `SendExternalBeginFrameWithTiming`), A becomes the default everywhere after a re-run.
- An OS/rate that passes neither row stops that OS's M2 for that rate (§6.1); it is not silently relabelled.

### 5.7 Not frame-locked, and the Mac Studio
Not frame-locked: web outputs (IDEA's stated limitation) and two channels relative to each other (each has its own epoch).
Genlock and cross-channel lock need the NDI Advanced SDK and are out of scope.

Known host issue: the org's Mac Studio currently has a degraded host timer (replayServer finding: about 19 ms p50 late at
59.94 since 2026-11-18). Frame-pacing and recovery-time measurements on that machine are void until it is fixed, so S1, S7 and
the M6 soak run on other machines (R9).

---

## 6. Risks and their failure conditions

| # | Risk | Fails when (measurable) | Detection | Mitigation / fallback |
|---|---|---|---|---|
| R1 | External begin-frame unusable on an OS (CEF #4311 timing, #4166 incomplete frames on macOS x86_64 with the Rust crate) | S1a/S1b mode A misses the A row of §5.5 (any repeat, skip, tear or key mismatch) in a 10-min oracle run | S1 harness: oracle on paint dumps (M1) and at an NDI receiver (M2) | Mode B on that OS if it passes its row (status per §6.1). If neither mode passes at 50 Hz: **stop** for 50 Hz on that OS (§6.1); 50 Hz formats stay required until Caleb decides (Q4). |
| R2 | CPU readback + conversion too slow | p99 of paint copy + convert + submit > 8 ms per 1080p frame, or any `slots_skipped` with 2 channels at 1080p59.94 on reference hardware | Health histograms (S2, M2 bench) | LUT split over threads → SIMD (std::arch), both inside v1. If still too slow: **stop**; the `accelerated_osr` path becomes a v1 task by ADR, not a v1.x deferral, unless Caleb approves a deferral (§6.1). |
| R3 | 2160p formats (33 MB/frame, ≈1 GB/s at 29.97) | 2160p29.97 or 2160p25 30-min oracle run misses the mode's row on reference hardware | M6 format runs | The "needs a strong GPU" label (already in UI.md) is fine only if the run passes. Removing 2160p from the format list is a **Caleb-approved deferral only** (Q4); otherwise M6 is not done. |
| R4 | grafton-ndi single maintainer (615/619 commits in 2026); API breaks | a needed fix is not released within 30 days, or 4.0 breaks the API | Renovate, issue tracker | `noplayout-ndi` trait boundary; own `libloading` wrapper over the MIT headers + `NDIlib_v6_load` (about 1 kLOC). |
| R5 | cef-rs moves fast and runs ~2 Chromium majors behind upstream (156 vs 158) | a bump breaks the build or S1; a Chromium CVE matters for trusted local pages | CI on Renovate PRs | `=` pin, bump PRs gated on S1 + pixel tests; pages restricted to the engine origin (§2.12). |
| R6 | macOS bundling: CEF framework + 5 helper apps inside a Tauri-built `.app`, signing with per-helper entitlements (`allow-jit`) | the renderer helpers fail to launch from inside the app bundle, or notarization rejects | S5 (M0 dev bundle), M6 notarization dry run | Custom xtask bundling for macOS (build the Tauri app, then insert `noplayout-renderer.app` built by `bundle-cef-app` under `Contents/Frameworks/`, sign inside-out). |
| R7 | Linux: WebKitGTK UI quirks (Tauri), CEF OSR without a display | UI unusable on NVIDIA/Wayland, or CEF fails to init without X/Wayland | M0/M4 manual check on Fedora KDE Wayland + an NVIDIA box; CI under Xvfb | `WEBKIT_DISABLE_DMABUF_RENDERER=1` default on Linux; CEF `--ozone-platform=headless` test in S4. A windowed cef-rs UI host (E-003 option c) is a **new shell and packaging implementation**, not a flag: if needed it is a separate ADR, its own cards and Caleb's approval (§6.1). |
| R8 | Web fill/key filter precision or browser differences (OBS's CEF, vMix) | `/key` page differs from the NDI KEY by more than 2 LSB for a ≥ 16 in the CEF pixel test | M3 pixel test (after first air, D-031: no web output exists before M3, so R8 cannot affect first air) | WebGL pass on the layer root. |
| R9 | OS timer jitter; the Mac Studio's degraded timer | S1 timer probe p99 > 1 ms late on a reference machine | timer probe in S1 (sleep to deadline, histogram) | Spin margin raise; run timing gates on healthy hosts only. |
| R10 | Misbehaving graphics (load never resolves, throws) | one bad graphic blocks a layer or the channel | host runtime timeouts (10 s / 5 s), conformance tests with bad fixtures | Instance marked failed with a plain message; layer stays usable; renderer unaffected. A graphic that hangs the page is K3a/K3b (§2.13). |
| R11 | *(superseded by D-013)* OES test data | — | — | D-013: the corpus is ported from `unc-virtual-score-server`; no recording gate. STATUS.md carries D-013's stated limitation. |
| R12 | *(superseded by D-012/D-014)* Basketball package | — | — | Supplied, public, Apache-2.0 with OFL fonts; committed under `fixtures/` in M0. |
| R13 | Hosted CI runners can't run CEF OSR (no GPU, session) on a lane | conformance/pixel jobs crash on that lane after software-GL flags (`--disable-gpu`, SwiftShader) | M1 CI | That lane builds + unit-tests only, and **every milestone** on that platform needs a local `cargo xtask preflight` evidence file at the milestone commit (§8.2). It is never a permanent skip with no replacement run. Linux (Xvfb) and macOS arm64 must run them in CI. |
| R14 | Two renderers + preview × 4 channels exhaust CPU/GPU/RAM | 4 × 1080p59.94 with standbys and previews misses the oracle row on reference hardware | M6 4-channel run | Previews drop to 15 fps or pause when no monitor is watching; standby paint rate drops from 1/6 to 1/12; Health shows the cost. If still failing: Q1 (standby per channel). "Up to 4 channels" stays. |
| R15 | Receivers disagree on NDI alpha (vMix premultiplied option, TriCaster switch, DistroAV) | a supported receiver shows dark or bright edges with the default | M2 interop matrix (NDI Studio Monitor, OBS+DistroAV, vMix if available) | Per-mode fill-type default + hint text; documented receiver settings. |
| R16 | OS grabs Ctrl+Space (macOS input sources, Linux IBus/fcitx) | the typing-safe TAKE alternate never reaches the app | Settings → Hotkeys "Test" box (truth), plus macOS `com.apple.symbolichotkeys` keys 60/61 and a Linux IBus/fcitx process check for the warning line | User remaps; warning shown (answers Usopp's question: the Test box detects it on every OS, the warning can be predicted on macOS and Linux only). |
| R17 | Single engine process is a single point of failure for all channels | supervised engine restart → first restored NDI frame > 5 s | M6 crash test | Keep the engine small and panic-free (`panic = "abort"` is not used; per-task `catch_unwind` around plug-in decoders); restart budget measured. |
| R18 | Unauthenticated LAN control (IDEA default) | someone on the production LAN takes or clears graphics | logged source addresses | Token + scope under Advanced; documented; Caleb may flip the default (E-034). |
| R19 | Shared Anthropic budget runs out mid-milestone | Fable unavailable for review | `hermes usage` | Per model-routing: build on flash-next/Codex, frontier review queued; never silently downgraded. |
| R20 | Warm standby costs too much (a second CEF per channel) | S7/M6: standby adds > 60 % CPU or > 400 MB RSS per channel on reference hardware, or makes 4 channels miss the oracle row | Health per process; S7, M6 4-channel run | Lower standby paint rate (1/12), share the preview browser into it (already), then Q1's option of standby per channel. Not silently turned off. |
| R21 | Poison action hangs both replicas | K3b in conformance or in the field | §2.13.1 detector | Cold restore without the quarantined action; the instance is named on the On-air strip. Cold-path time is not guaranteed ≤ 2 s (Q1, D-015: best effort). |
| R22 | iceoryx2 0.10.1 does not fit (API, overflow semantics, dead-publisher cleanup on Windows/macOS) | S8 shows extra copies, blocking writers, or leaked shared memory after `kill -9` | S8 in M1 | Own 4-slot ring over memmap2 + platform shared-memory objects (§3); same protocol (§5.3). |
| R23 | Standby replicas diverge (non-deterministic graphics) | `ReplicaDiverged` persists after a rebuild | divergence check (§2.13.4) | Instance labelled non-deterministic in Health; recovery for it is "as the standby shows", stated, not hidden. |
| R24 | A wrong or missing time declaration makes a standby claim **Exact** when it is not, or the shortfall exceeds the flagged `L` (review 2 N1; review 3 N7: an undeclared message timer) | any kill → rebuild → second-kill case (§2.13.6) shows an unflagged shortfall, or one above `L`; the declaration audit finds an unlisted timer | S7a/S7b, M6, CI audit | Undeclared graphics are already worst-case; declarations list every timer (E-058) and a CI scan gates them; the recovery-probe negative control proves a false declaration is visible; a wrong sidecar is fixed in the sidecar; an engine bug in fidelity tracking blocks M1. Never shipped as "best effort" |
| R25 | The paint probe (`invalidate`) does not produce a paint under external begin-frame on some OS, or costs too much on a static scene (E-057) | S7a: a probe unanswered by a healthy static page, or probe repaints visible in the oracle's counters | S7a | Mode A also posts a begin-frame with the probe; second variant `was_resized()` (forces a full-view repaint; also in the cef 156.7.0 `ImplBrowserHost` bindings). If neither works on that OS, K2g there is caught only by the slower detectors (K4's UI-thread latency, K1/K2 exits) and marked **partial** for K2g on that OS in §6.1; the rev 2 "rAF advancing" rule is not brought back |

### 6.1 Fallback completion status (review 1 F9)

A fallback never turns a missing requirement into "done". Each one has a status that says what it means for the milestone:
**in scope** (the fallback still meets the requirement), **partial** (the milestone stays open; STATUS.md names the gap and
the next step), **stop** (work on that item halts and Franky reports to Caleb with numbers), or **deferral** (only with
Caleb's written approval, recorded as a D-nnn). Evidence owner = who produces the measurement that decides it.

| Risk | Fallback | Status if used | Evidence owner | Evidence |
|---|---|---|---|---|
| R1 | mode B at 59.94/29.97 | **partial** for the soak bar (Q3, D-015), in scope for output continuity | build card for S1 + Franky review | S1b oracle report per OS |
| R1 | both modes fail at 50/25 on an OS | **stop** for those formats on that OS; **deferral** only by Caleb (Q4; D-015 keeps all formats required) | same | S1b report |
| R2 | threads/SIMD | in scope | M2 card | S2 numbers |
| R2 | accelerated OSR path | **stop** until an ADR + cards exist; deferral only by Caleb | Franky | S2 + M6 4-channel numbers |
| R3 | "needs a strong GPU" label | in scope if the 2160p runs pass | M6 card | 30-min oracle runs |
| R3 | drop 2160p from the list | **deferral** only by Caleb (Q4; D-015 keeps all formats required) | Franky | same |
| R3 | hardware class for UHD (D-055, Caleb 2026-12-07) | **2160p25 A: in scope on M2-class (8 GB) hardware** (10-min S1b pass, kit m1-241). **2160p29.97/50/59.94 A: need bigger hardware** — *not passed* on M2-class (29.97 host stalls; 50/59.94 renderer 44–52 / 39–45 paints/s), still in the format list, not a deferral and not a removal; unexercised on larger hardware until one is named | Franky | `docs/spikes/results/m2-formats-20261207/`; 30-min runs (§6.2) still owed |
| R4 | own libloading NDI wrapper | in scope | build card | loopback + oracle runs |
| R5 | hold the cef pin | in scope | Renovate PR | S1 + pixel re-run |
| R6 | custom macOS bundling | in scope | M0/M6 card | notarization dry run |
| R7 | windowed cef-rs UI host | **stop** + separate ADR and approval | Franky | M0/M4 Linux manual check |
| R8 | WebGL key pass | in scope | M3 card (after first air, D-031) | pixel test |
| R13 | CEF tests local-only on a lane | **partial** CI coverage, accepted only with a `preflight` evidence file at every milestone commit on that platform | milestone card | `preflight.json` linked in the PR |
| R14 | lower preview/standby rates | in scope | M6 card | 4-channel oracle run |
| R20 | standby per channel optional | **deferral** of "≤ 2 s on every channel" only by Caleb (Q1; D-015 keeps the standby on every channel) | Franky | S7 + M6 numbers |
| R22 | own shm ring | in scope | M1 card | S8 report |

### 6.2 Acceptance coverage (platform × format × test)

| Test | Windows 11 x64 | macOS arm64 | Linux x86_64 | macOS x86_64 |
|---|---|---|---|---|
| Build, clippy, fmt, unit tests | CI | CI | CI | CI |
| CEF conformance + pixel goldens (EBU + Basketball) | CI if R13 allows, else `preflight` | CI | CI (Xvfb) | CI |
| Pacing oracle S1b: all 8 formats, 10 min each, chosen mode | reference PC | reference Mac mini | named Linux box | CI runner, informational only (VM timing is not acceptance) unless Caleb names an Intel Mac (Q6) |
| Recovery S7/M6: K1–K6, 20 runs of K1 | reference PC | reference Mac mini | named Linux box | CI runner, K1 functional only |
| 2 h soak at 1080p59.94 (IDEA) | reference PC | reference Mac mini | — (not required by IDEA; 30-min run) | — |
| 30-min runs: 1080p50, 2160p29.97, 2160p25, 2 channels, 4 channels | reference PC | reference Mac mini | named Linux box | — |
| Installer + M4 show smoke on a clean machine/VM | yes | yes | yes | yes (CI or VM) |

Every milestone report lists, per row, *passed* (with the commit and an evidence link), *skipped* (with the reason) or *not
yet exercised*; skipped and unexercised checks are never counted as passed.

**When each column binds (D-019, D-020, D-031).** The macOS arm64 column binds at **M6-Mac (first air)** on the M2 Mac
mini. The Windows 11 and Linux timing, recovery and soak rows bind at **M6 Windows/Linux**, after M3 and M4.5, and are
reported as `pending (D-019)` until then; their build, unit and CI-runnable functional rows bind at every milestone. The
"M4 show smoke" is NDI only at M6-Mac (D-031 (1)); from M6 Windows/Linux it includes the web half that M3 adds. Web
output checks (M3) and data-source checks (M4.5) are `pending (D-031)` at M6-Mac, never counted as passed. Where §6,
§6.1 or §2 say "M6", read M6-Mac for macOS arm64 and M6 Windows/Linux for the other platforms.

---

## 7. Milestones and tasks

Rules carried into every milestone: each ends runnable, with `cargo fmt --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo test --workspace`, `npm run check` and `npm test` green on all CI lanes, a "How to try it" section
in README.md, `STATUS.md` updated and a git tag (`m0`…`m6`, `m4.5`, `m4.5-s1` for M4.5's first slice, and `m6-mac`
for first air). **No fake features:**
anything partial carries `// TODO(Mx):` plus a STATUS.md line; NDI and CEF are never simulated in a test that claims
they work. Real-output tests skip in CI with a printed reason only when the runtime is absent, and they run locally before
the milestone is called done.
Every design choice in a milestone lands with its ADR in the same PR (org ADR rule). Cards are Rayleigh's to create after
approval; build-tier routing follows `model-routing` (flash-next lane first, frontier review). The clock, NDI conversion
and recovery code deserve frontier attention because they are timing- and on-air-critical.

**Order (D-031, amended by D-060, D-062 and D-066).** The sections below are in build order: **M0 → M1 → M2 → M4 → M5 A0
(contract freeze) → M4.5-S1 → the rest of M5 → M6-Mac (first air)**, then **M3 → M3-R (tablet remote page, D-062) →
M4.5-S2…S4 (the rest of M4.5) → M6 Windows/Linux**, unless Caleb re-orders S2–S4. M5 and M6-Mac slip by the length of
M4.5-S1 (D-060); nothing before M3 moves for M3-R, and S2–S4 slip by its length (D-062).
**D-066 (2026-12-14)** adds a milestone, **M4.6 Data integration, rosters and replication**. Its prerequisites are
split: its **ingest** work (tasks 1–3: ADRs, entities in the store, mapping profiles) needs only M4.5-S3's pollers, but
its **completion** needs M4.5-S4, because task 4 and its Done-when extend S4's resolved-values view and pre-air check.
So it starts no earlier than S3 and closes no earlier than S4. Its place is **proposed, pending Caleb**, and not part
of the approved order until he answers:
- **"M4.6 first"** (this plan's proposal): **… → M4.5-S2 → S3 → S4 → M4.6 → M6 Windows/Linux**; M4.5 closes as one
  unit with its OES soak, and M6 Windows/Linux would then slip by M4.6's length.
- **"M6 first":** **… → M4.5-S2 → S3 → S4 → M6 Windows/Linux → M4.6**; nothing already approved moves, and M4.6's
  own Done-when must then cover Windows and Linux, since M6 would not re-run it.

Until Caleb picks one, the approved chain above stands unchanged (no M4.6 build card is created), and the for/against
is in §7 "M4.6", "Order against M6 Windows/Linux". Milestone names and
tags keep their numbers (`m3`, `m4.5`, `m5`); only the order changed. M4.5-S1 is tagged **`m4.5-s1`** when its PR
merges and its Done-when holds; S2 and S3 take `m4.5-s2` / `m4.5-s3` if they merge on their own, and `m4.5` marks the
end of S4 (all of M4.5). M5 is tagged `m5` once, at its end; A0 gets no tag. M3-R is tagged **`m3-r`** when its PR
merges and its Done-when holds; M4.6 is tagged **`m4.6`** at its end.
A milestone may use only what is built before it in this order. Where rev 4 had put something an earlier milestone now
needs into M3 or M4.5, it has moved to the earliest milestone that needs it, and both sections say so. Items D-031 moves
out of M4 and M5 into M3 are listed in M3 under "Moved here by D-031" and are run there unchanged. M4.5-S1 has its own
section, between M4 and M5 below; M3-R has its own section right after M3; the M4.5 section after M3-R now covers
S2–S4, and M4.6 has its own section after it. "M5 A0" is M5's first package, the
Edit-mode contracts and package boundaries; the rest of M5 builds on it after S1.

### M0: Workspace skeleton, CI green
Tasks:
1. Repo basics: `LICENSE` (Apache-2.0, D-010) + `NOTICE` (NDI trademark line, IJG credit, CEF/Chromium and OGraf notices),
   `README.md`, `STATUS.md`, `.gitignore`, `rust-toolchain.toml` (1.100.0),
   workspace `Cargo.toml` with all §3 pins, `deny.toml` (E-032), `.editorconfig`, `docs/adr/` with `README.md` index and one
   ADR per accepted DECISIONS.md entry (E-035). `AGENTS.md`/`CLAUDE.md` from the GeneralDocuments template: headless workers
   cannot write those files, so the body goes in a `.txt` file in the PR for Caleb or an interactive session to apply.
2. Crate skeletons (§2.2) that compile on every lane; `noplayout-proto` with `Hello/Ping/Pong` and round-trip tests.
3. `noplayout-engine`: starts, takes the single-instance lock, serves `GET /api/v1/health` on 127.0.0.1, logs to rolling files.
4. `noplayout-renderer`: `execute_process` → `initialize` → one OSR browser on `about:blank` → `Hello{cef_version}` over IPC →
   clean shutdown on `Shutdown`. `noplayout-output`: starts, sends `Hello{epoch}`, exits on `Shutdown` (no NDI yet).
5. `noplayout-app`: Tauri v2 window with a Svelte placeholder that spawns or attaches to the engine and shows "Engine:
   running · Renderer: CEF 156.0.31 OK" from `/api/v1/health`.
6. `xtask`: `cargo xtask cef` (export-cef-dir into `target/cef/<ver>/<target>`), `cargo xtask run` (dev-bundles the renderer
   on macOS with `bundle-cef-app`, then runs the app), `cargo xtask preflight` (runs the local CEF/NDI/timing checks a lane
   can't, and writes `target/preflight/<os>-<arch>-<commit>.json` with each check's result: R13, §8.2). **Spike S5:** macOS
   dev bundle layout works from the workspace.
7. CI workflow (§8) on four lanes, plus `cargo deny check`.
8. Fixtures (D-014): commit the Basketball package as `fixtures/basketball-ograf-package/` with a NOTICE line naming Caleb
   as author, `OFL-Barlow.txt` kept with the fonts, and remove the local `.git/info/exclude` entry. Port the OES corpus
   (D-013) into `fixtures/oes/` (protocol data and vectors only; no venue names or addresses).

Done when: all four CI lanes are green on the M0 commit, and on a real Windows 11 x64, macOS arm64 and Linux x86_64 desktop
`cargo xtask run` opens the noPlayout window showing "Engine: running" and the renderer's CEF version (screenshot per OS in
the PR). macOS x86_64 is proven by its CI lane running the same smoke headlessly (`noplayout-engine --self-test` spawns a
renderer and checks `Hello`).

### M1: OGraf host runtime + CEF offscreen renderer + output clock (no NDI) + early spikes
Tasks:
1. Vendor OGraf v1 (schemas, examples) at 945f8bb; `library` import + validation + serving (E-024).
2. `web/host`: `ograf-host.js` per §2.5 (incl. `Beat`, `seq`/generation on results), `renderer.html`, vitest suite with
   misbehaving fake graphics (never-resolving load, throws, out-of-order promise resolution).
3. Host protocol on the engine (`hostbus`) with `ts` on every action (§4.3), journals (§2.13.2), snapshots, registration and
   authority (§2.14); a dev CLI `noplayout-engine ctl load|play|update|stop|custom|kill-renderer|hang` drives it (the rundown
   comes in M4).
4. Renderer: transparent OSR program browser, paint ring writer (§5.3), active/standby roles, mode A begin-frame thread and
   mode B, launch token hand-off. **Spike S8** (iceoryx2 vs own ring, E-042): zero extra copy, writer never blocks, `kill -9`
   of the writer on all three OSes leaves no leaked shared memory after the output process restarts.
5. Output process without NDI: channel clock (§5.1), ring reader and selector (§5.3), the `FrameSink` trait with
   per-plane sender threads, one-deep queues and the progress monitor (§5.4) driving `DumpSink` (`--dump-paints <dir>
   --frames N`: raw dumps with `k`, `tc(k)` and the paint chosen), the paint-probe check (K2g, E-057), `fault-inject`
   feature (§5.5). M2 adds `NdiSink` behind the same threads.
6. `noplayout-oracle` + `fixtures/frame-oracle` (source-domain time base, §5.5) + `fixtures/recovery-probe`; oracle unit
   tests on synthetic frames, the model cases of §5.5 as unit tests, and the eight injected faults (§5.5) each failing on
   the dump path (injection 8 blocks a `DumpSink` sender thread); plus the 3 s stuck-sink case recycling the output process.
7. **Spike S1a** (paint-level pacing, A vs B, per OS, 59.94 and 50; provisional, §5.6) and **S2** (readback + copy +
   conversion cost at 1080p and 2160p). Provisional mode recorded in STATUS.md and an ADR draft; the ADR is final in M2.
8. Supervisor: active + warm standby per channel, failure kinds K1–K4 and K6 (§2.13.1), warm promotion, standby rebuild, cold
   restore, the per-page fidelity record and standby eligibility (§2.13.3a, E-052, E-058) with the Basketball sidecar
   declarations and their CI declaration audit,
   the loop guard. **Spike S7a** (recovery, paint level): the harness injects K1, K2, K2g, K3a and K4 with the **Basketball
   on-air set** (scorebug, ticker cycling, sponsor bug) and the two recovery-probe fixtures loaded; t1 = the first output slot
   whose paint decodes (oracle + Basketball reference crops) to the expected state. 20 runs per kind per OS, plus the cold
   path with the standby disabled. Includes the `addPoints` ×257 and `startClock` cases, the kill → rebuild → wait → second
   kill cases 1–3 and 5–8 (8 with a second CEF page), the recovery-probe declaration cases incl. the negative control, and
   the static-scene control (§2.13.6). K2g is injected as a GPU-process stall (`SIGSTOP` of the
   GPU child on Linux/macOS, `NtSuspendProcess` on Windows) and checked to fire with rAF advancing and with rAF stopped;
   S7a also confirms that `BrowserHost::invalidate` under `external_begin_frame_enabled` yields a paint on each OS (§2.4).
9. Conformance harness (`tests/conformance`): every EBU example and every Basketball graphic, unmodified, through load → play
   → each step → update → each custom action → stop → dispose in the real CEF renderer; assert return payloads, zero console
   errors, `currentStep` semantics (O6/O7), `stepCount: -1` handling.
10. Pixel tests: the alpha-ramp fixture and a gradient/shape fixture rendered to PNG and compared with goldens (shape goldens
    are OS-independent within ±2 LSB; text goldens, if any, are per OS); Basketball goldens per OS.

Done when: (a) the conformance suite passes for all nine EBU examples (`bar-chart, headline, l3rd-name, minimal, ograf-logo,
renderer-test, responsive-lower-third, scoreboard, weather`) and the six Basketball graphics on Linux and macOS arm64 in CI and
on Windows by CI or `preflight`, with no console errors; (b) IDEA's M1 test: the Basketball scorebug renders and animates
offscreen at 1080p59.94 and its saved paint sequence shows correct alpha: background alpha 0, antialiased edges between 1 and
254, and the alpha-ramp fixture's 16 patches within ±1 LSB of nominal; (c) the S1a, S2 and S8 reports exist with measured
numbers and the provisional mode; (d) **S7a gate**: on each of Windows 11, macOS arm64 and Linux, the warm path meets its
fail lines (§2.13.5: K1 ≤ 500 ms, K3a/K4 ≤ 1,000 ms) in 20 of 20 runs, both Basketball recovery tests give the expected
result, and the cold-path times are recorded; the kill → rebuild → second-kill cases give their expected exact/flagged
results with the standby indicator correct before each kill, and the static-scene control shows no false `PaintStall`.
If (d) fails, M2 does not start and Franky reports to Caleb with the numbers.

### M2: NDI output: Fill+Alpha and Separate Fill & Key, test pattern, health
Tasks:
1. `noplayout-ndi`: trait, grafton-ndi implementation, runtime detection with searched paths and the OS-specific install link,
   "Check again".
2. `noplayout-pixels`: un-premultiply (LUT, threads), shaped/unshaped fill, key, with exhaustive unit tests over all (a, c)
   pairs and a criterion-style bench (`cargo bench -p noplayout-pixels`).
3. `NdiSink` behind M1's sender threads, snapshot pairing, backpressure, progress monitor and K5 slow/stuck handling with
   output-process recycle (§5.4, E-055), counters, diagnostic metadata, `connection_count` polling, in the output process.
4. Test pattern graphic (§2.10.3) and `POST /api/v1/outputs/test-pattern`.
5. Monitor taps (program from the output process, preview from the standby) + monitor sockets + `/ws/monitor` + **Spike S3**
   (IPC and JPEG cost at 4 channels × 2 sources).
6. Minimal operator-facing surfaces from the approved mockups: Program monitor tile and the Health panel's channel block
   (frame rate, dropped, duplicated, receivers), NDI branding (link, ®, About text).
7. Receiver-side oracle harness (`tests/ndi_oracle.rs`, real runtime; prints "skipped: NDI runtime not found (searched …)"
   otherwise): an NDI `Receiver` process decodes FILL+KEY or Fill+Alpha per §5.5; checks resolution, `FrameRate`, timecode
   steps and FILL/KEY equality, oracle counters, and the alpha round trip `premul → straight → re-premul` within 1 LSB for
   a ≥ 16. The eight injected faults run here too.
8. **Spike S1b** (receiver-level pacing, final; §5.6): per OS, both modes at 59.94 and 50 for 10 minutes, then all eight
   formats for 10 minutes each in the chosen mode. Final ADR.
9. **Spike S7b** (recovery at an NDI receiver): S7a's matrix plus K5 (slow 300 ms and stuck 3 s, the latter measuring the
   recycle and the receivers' reconnect time; one informational try of a same-name second sender, §5.4) and K6, with t1
   measured at the receiver (§2.13.1).
10. Interop matrix: NDI Studio Monitor (NDI Tools, not redistributed), OBS + DistroAV, vMix if a machine has it.

Done when: with the NDI 6.4 runtime installed on two machines, NDI Studio Monitor and OBS (DistroAV) on the second machine
show `NOPLAYOUT Main` keyed cleanly over a background, and `NOPLAYOUT Main FILL` / `KEY` line up when keyed (no edge fringe
on the alpha ramp); the receiver-side oracle passes its mode's row of §5.5 for every format on Windows 11, macOS arm64 and
Linux (zero repeats, skips, tears, key mismatches and timecode errors in mode A; mode B only within its declared
rate-conversion bound); every injected fault fails its detector; S7b meets the same fail lines as S7a measured at the
receiver, with no source gap > 100 ms for K1–K4; the test pattern appears on every NDI source; the Health block shows
receiver counts that change when a receiver connects and disconnects. Separately: NDI runtime absent → red light with the
install link, web side unaffected, no crash. Bench check (D-010): on Caleb's switcher, Separate Fill & Key with the default
**Shaped** FILL keys the alpha-ramp and an antialiased-text graphic with no dark or bright fringe at the switcher's normal CG
key setting. If Unshaped looks right instead, the default flips before M2 closes and the result is recorded in the E-009 ADR.
Any OS/rate that passes only mode B, or neither, is reported with its §6.1 status; it is not counted as passed for the soak
bar.

### M4: Playout mode + settings store + Output Setup wizard + OGraf Server API (+ Take IDs)
Tasks:
1. Settings store (§2.11): one owner with `effective_rev` and `If-Match`, the apply transaction (validate → plan → pending →
   apply with undo → commit), migrations framework with backups, last-good as last-successfully-applied, rejected-file
   report. Fault matrix, each asserting effective state, the files on disk and what the next start loads: truncated file;
   invalid value; old version migrated successfully (backup written first); old version whose migration fails validation;
   future version refused and never overwritten; first start on a clean profile creates last-good; crash injected after
   the pending write, after the `settings.json` rename and before the last-good write; two concurrent writers (UI autosave
   and `PUT /settings`) with one getting `409`; channel 1 restarts but channel 2's NDI sender name is taken, rolled back; new
   HTTP port already bound, rolled back with the old listener still serving; read-only directory. Plus every row of the
   §2.11 failure table (E-054) by injection: pending write fails; `settings.json` temp write, `fsync` and rename each fail
   after all resources applied (resources undone, old document served, `503`); directory `fsync` fails after the rename
   (`200` with warning, new rev); last-good write fails (`200` with warning); pending delete fails, then restart (leftover
   deleted by hash match, nothing rejected); power-cut simulation that discards the rename (old settings come back, the
   candidate lands in `rejected/`); an undo fails during rollback (degraded state reported by API and Health, a following
   `PUT` plans from the running resources). After each: `GET /settings`, the running resources, the files on disk and
   the next start's loaded document are all asserted.
2. Shows + rundown model with Take IDs (E-021): uniqueness (inline error on duplicate, D-010), auto-increment assignment,
   renumber, paste remap, undo journal.
3. Playout engine (§2.7): preload cue, TAKE, NEXT STEP, Take & advance, OUT, CLEAR LAYER/ALL (cut), live update and pending
   changes, custom actions with schema-validated payload forms, generations and ordered result commit (§2.14). Preview
   browser in the standby renderer.
4. API: OGraf Server API (`/ograf/v1`) with a conformance test generated from `server-api.yaml`; `/api/v1` with Take ID routes;
   `/ws/events` with tally; OpenAPI at `/api/docs`.
5. RossTalk-compatible listener (§2.9.3; D-010, off by default), with a test transcript of the commands the Companion
   XPression module and a Carbonite CG-device preset send.
6. UI to Usopp's approved rev 3: shell + top bar lights, Output Setup wizard, Playout (rundown with Take ID column, monitors,
   on-air strip incl. the recovery flags of §2.13.3 as Usopp words them, schema-generated data form, transport with Take ID box
   and its pending/unknown states), Settings (Outputs, Hotkeys incl. Take ID keys and the Ctrl+Space Test box, Remote control
   incl. "Fire by Take ID"), Health (incl. standby state, journal length, per-page lag), restore and rejected-settings
   prompts. Hotkey rules per UI.md §0.6 (paused while typing, typing-safe alternates). **NDI only (D-031 (1)):** the wizard
   and Settings → Outputs set up NDI channels; the Web output controls, the frame-lock note and web rows in Outputs and
   Health are not shown until M3 (no fake features). Per-page lag here covers the CEF pages (program, standby, preview).
   Port-in-use detection with "next free port" and the UI.md §1.5 wording, for the server-wide port (API, Companion,
   remote control), moved here from M3 by D-031.
7. Channel restart on format/NDI-mode change with confirmation; on-air journal persistence; restore prompt (Enter = Restore).
8. `docs/test-shows/basketball-show.md`: a 30-step show script (pregame, scorebug on, lower thirds by Take ID, matchup steps,
   ticker, clears), plus `scripts/show-api.sh` that runs the same show through HTTP only. The scorebug's clock in it is run
   with `startClock` / `stopClock` / `setClock` (no data source before M4.5; §2.13.3a "Game clocks at first air").
9. The §2.14 authority and handoff tests against CEF pages (program pages, standby rebuilds), now needed before first air
   (D-031); their web-mirror versions stay in M3.

Done when: from a clean profile, the wizard sets up 2 NDI channels and the test pattern runs; the Basketball package
(and EBU examples) import; the 30-step show runs **twice**: once from the UI by keyboard only (Take ID + Enter + Space, →, Esc,
Shift+Esc) and once from `scripts/show-api.sh` alone, with the NDI outputs showing the right graphic and step at every
checkpoint (the API run also asserts engine state and program-renderer pixels at checkpoints); the web half of this check
(Web + NDI wizard setup, web outputs at every checkpoint) is M3's (D-031 (1)); a Companion button using the
documented HTTP request takes a graphic by Take ID, and with the RossTalk listener switched on, the Companion XPression module
(or `nc` sending the same lines) cues and takes by Take ID; typing a Take ID that another item already uses shows the inline
error and changes nothing; killing the app and engine mid-show (a cold start) and relaunching offers Restore, and Enter
brings the graphics back on their steps with scores changed by `addPoints` intact (killing only the app reattaches with
nothing replayed); the §2.11 fault matrix passes in full; Usopp's review of the built screens against the mockups has no
open blocking findings.

### M4.5-S1: Show variables and linked fields (D-059, D-060; after M5 A0, before the rest of M5)
The first slice of M4.5, moved before first air by D-060 to fix what M4's first live use found: the scorebug's score and
clock buttons only worked on air (they poke the on-air copy, which OUT throws away), and OUT → TAKE reset the score and
clock. S1 builds the variable store with its one built-in source, Show variables, and links item fields to them (§2.8).
No transport, decoder or file source: those are S2 and S3. The build target is UI.md **rev 5** (D-061; its S1 column)
alongside rev 3/4. Design choices land as **ADRs 0171–0175** in S1's PR (0171 store and Show-variable persistence, 0172
variable API and remote names, 0173 clock variable, 0174 linked fields, 0175 UI-level decisions only if needed;
0176–0180 spare). The timing path (renderer pump, guard, lead) and the recovery thresholds are not touched. Tag
`m4.5-s1`.

Tasks:
1. **Variable store (ADR 0171).** Pure logic (types, validation, ops, clock arithmetic, formats and their inverses) in
   `noplayout-datasource`, no I/O; the Playout actor owns the store at runtime, so variable ops, link resolution, TAKE and
   autosave are ordered by one actor. Saved with the show, values included (D-060): `variables[]` plus per-item `links`
   and `hiddenActions`; show schema version bumped with a migration (an M4 show loads with no variables and no links)
   and the existing newer-version refusal rule; autosave as today, a running clock saved as its anchor, never per tick.
2. **Show variables (ADR 0171).** Number (integer in S1), Text, Yes/No and Clock; unique name, optional sub-label, start
   value, In Playout, order; Number min/max and up to 8 step buttons; Text quick values; at most 200 per show; type
   locked once a field links to it; **Reset for a new game** (every variable to its start value, every clock stopped at
   its first reset value); delete turns its links into typed fields holding their last value.
3. **Variable API (ADR 0172).** `/api/v1/variables` list, create, update, delete; `set`, `add` (number, clamped to
   min/max), clock `start` / `stop` / `reset`, `reset-all`; routes addressed by a **remote name** that renames don't
   change, so Companion buttons keep working; link and hidden-action routes on items; the same auth and access gate as
   today's remote-control routes; OpenAPI and wire fixtures; `/ws/events` snapshot gains the variables and a
   `variableChanged` event per change (clocks emit on state change only, never per tick). HTTP only; no RossTalk verbs.
4. **Clock variable (ADR 0173).** Count down or up on the engine's server clock (ADR 0047) with ADR 0144 §8 semantics
   (start doesn't rebase a running clock; stop freezes at the op's own timestamp; set and reset keep run/stop; a
   countdown stops itself at exactly 0); **keeps running while the graphic is off air** (D-060); countdown displays round
   up, count-up rounds down; tenths under a minute optional; a running clock carries on across an engine restart (UTC
   anchor; the wall-clock-step risk is named in the ADR); a **follower** clock (shot clock) starts and stops with its
   leader, one level only. The seam for M5's Designed clocks (running + value-at-timestamp) is named, not built.
5. **Linked fields (ADR 0174).** Top-level scalar schema fields link to a variable with a format (§2.8 "Formats", S1
   set); one effective-data function feeds TAKE, cue, live updates and restore; on air a change reaches every linked
   instance coalesced ≤ 50 ms per item, and a running linked clock is pushed at each display-unit boundary; ❄ frozen
   items hold it as a pending change; off air nothing is sent and the next TAKE loads current values; typing in a linked
   field sets the variable through the format's inverse; Unlink keeps the value as typed; hidden actions per item
   (UI-only: the API and Take-ID action route still run them). After any renderer recovery and a cold restore the engine
   pushes one update with the current effective data. No journal, checkpoint (E-056, E-059) or paint-probe (E-057)
   change.
6. **Basketball fixture show:** Show variables Game clock (down 20:00, tenths under a minute), Shot clock (down 30,
   follows Game clock, resets 30 and 20), Home/Away score (0–999, −1 +1 +2 +3), Period (quick values), fouls and timeouts
   per the scorebug manifest; one scorebug item with those fields linked, its own clock switch off and its clock and
   score actions hidden. Used by tests and the S1 kit; no presets UI.
7. **UI (rev 5 S1 cut, Usopp's wording):** Data sources with one entry, **Show variables** (table, New/Edit/Rename,
   Delete with Undo, Reset for a new game, Copy Companion request, Advanced remote name); the **Variables panel** beside
   the data panel (clock pill drawn from anchor + server time, Start/Stop/Set…/↺, follower line, step buttons);
   **⇄ on every linkable field** (picker, New show variable from the field, format step, link tag and its menu, the
   "changes everywhere" line, deleted-variable notice); hide the graphic's own actions per item; Settings → Remote
   control "Show variables" request table. Not in S1, and not shown: MANUAL / Back to live, Live from, source banners,
   DATA lights, Add data source, file cards, Mapping, Raw data, clock hotkeys.
8. **Companion re-point (D-060):** the score and clock buttons move from the scorebug's custom actions to the variable
   routes; a plain-words button → request list goes to Caleb with the S1 kit. No action → variable bridge.

Done when: (1) off air, `+2` on Home score over the API, then TAKE → the scorebug shows the new score, with no 409;
(2) on air, `+2` updates the scorebug within 100 ms plus one frame, and a ❄ frozen item holds it as pending; (3) OUT →
TAKE keeps score, period and fouls, and a running Game clock shows the time that passed while off air (±1 displayed
unit); (4) a renderer kill on air (the existing K harness) → after recovery the scorebug shows the current score and
the current clock; (5) an engine restart mid-game with the show reopened keeps the score, and a running clock has
carried on; (6) Game clock start/stop drives the Shot clock, a shot-clock reset keeps it running, and reaching 0 stops
only it; (7) Unlink keeps the value as typed, and deleting a variable turns its links typed with their last value;
(8) the show file round-trips, an M4 show file migrates, and a show saved by S1 is refused cleanly by the M4 build per
the existing rule; (9) `cargo fmt --check`, clippy `-D warnings` (macOS and the Windows target), core tests, web
check/test/build and all four CI lanes green on the PR; (10) one M2 mini run (Caleb launches it; Aqua session, noComms
running, D-053) from its own S1 kit folder and data folder, never the live M4 setup: rows 1, 3, 4 and 5 on NDI, plus a
10-minute 1080p59.94 row with a linked Game clock under a minute (10 Hz pushes) judged with the D-038 bar and compared
with the M4 baseline. Usopp's visual review of the S1 screens and wording check of new strings has no open blocking
findings.

### M5: Edit mode + OGraf export (builds to UI.md rev 3 §3 and IDEA §5.2; review 1 F3; before first air, D-031)
The target is Usopp's UI.md rev 3 §3 (`~/OrgWork/projects/noplayout/design/UI.md`, §3.1–§3.5), every control in its §3.2
table, both D (default) and A (Advanced) rows. Nothing in IDEA §5.2 is deferred; a deferral would need Caleb's approval.
M5 comes before M3 and M4.5-S2…S4 (D-031): it is checked on NDI and in the editor's own preview, and its data fields are
fed from the playout data form, the API and, since M4.5-S1 lands first (D-060), linked Show variables. **D-060:** M5's
A0 package (contracts) is frozen before M4.5-S1 and the rest of M5 is built after S1, so M5 slips by S1.

Tasks:
1. Designed-graphic document model (versioned JSON): elements (Rectangle, Text, Image, Clock, Group), bindings, the seven
   field kinds, segments In / Step 1…n / Out, per-element tracks and keyframes, update transitions, custom actions.
2. Generated `graphic.mjs`: a small embedded runtime (Web Animations API) with no external dependencies; segments map to
   `playAction` steps and `stopAction`; update transitions; custom actions jump to a segment or set a field; the declared
   recovery checkpoint (`v_noplayout`, §2.13.4) and the **Designed time model** (all time state derived from action `ts`
   and `serverNow()`, E-056), so Designed graphics restore exactly, internal clocks included; the property test of §2.13.4,
   and the load-frontier path with its deterministic edge tests and `fixtures/designed/checkpoint-probe` (§2.13.4 step 4,
   §2.13.6, E-059). Depends on `ts`, `TimeSync` and `serverNow()` on CEF pages (§4.3), which rev 4 listed under M3's
   host protocol completion: they are M5's to finish and test if M1's host bus has not (D-031), with the §4.3 tests run
   against CEF pages here.
3. Elements and properties (UI §3.2 Properties rows): Rectangle fill, linear gradient, border, corner radius; Text font, size,
   weight, tracking, alignment, shrink to fit; Image file and fit; Clock count up/down, formats M:SS and SS.t, internal or
   data-driven; all elements X/Y/W/H and opacity; Advanced rotation, blend, mask (on Group), exact anchor, text overflow
   rules.
4. Data fields → OGraf `schema` with GDD types: Text, Number, Yes/No, Colour, Image, Choice, List, each with a default and
   bindable to any bindable property (🔗); Advanced field id, GDD type, required, min/max, choices editor (Usopp Δ13 plain
   names in the UI, correct GDD types in the file). A field's live value comes from the playout data form, the API
   (`updateAction`) (D-031 (5)) and, from M4.5-S1, a linked Show variable; linking a field to a scoreboard or file
   source is M4.5-S2/S3's, which needs no editor change (links work from the graphic's schema).
5. Timeline: segment strip with ▶ per segment and `+ Step` (stepCount set automatically); tracks per element, keyframes,
   easing presets (Ease out, Ease in-out, Linear, Snap); scrubber, play/pause, loop segment; Advanced custom easing curve and
   numeric per-keyframe timing, update transition ("On data change…"), custom actions ("Actions…").
6. Canvas and editor (UI §3.1, §3.2, §3.5): frames from the editor's own preview renderer process (E-025, D-010) at editor
   resolution, handles drawn by Svelte; safe guides (action + title), grid + snap, reference image/still at 50 % never
   exported, zoom (fit, 50 %, 100 %); Elements tree with drag to reorder/group, eye and lock; Library with Designed/Coded
   badges, import, duplicate, rename, delete, show file location; preview renderer states Starting / Didn't start /
   Running.
7. Coded graphics (UI §3.3): locked design, name, thumbnail (capture or file), default data, segment play buttons.
8. Fonts: embed with an OS/2 `fsType` licence check; warn and fall back when embedding is not allowed (UI §3.4 wording).
9. Thumbnail rendered by the engine (CEF renderer frame → PNG).
10. Import/export (UI §3.4): import errors and warnings as specified; export validates against the vendored v1 schema, checks
    no external dependencies, renders the thumbnail, zip or folder; saving a graphic used in the rundown leaves on-air
    instances untouched.
11. Third-party check: SuperFly `ograf-server` (MIT) pinned to a commit in a test container, used as a smoke test only.

Acceptance fixtures (each built in the editor with no code, by a scripted UI test driving the Tauri window, exported, and
then played in noPlayout on NDI (on web outputs in M3, D-031 (5)); pixel comparisons are against the editor's own preview
frames at the named timeline points within ±2 LSB for shapes):
- **M5-F1 shapes:** rectangles with flat fill, linear gradient, border and corner radius; a Group with a mask.
- **M5-F2 text:** tracking, the three alignments, shrink to fit with a 40-character value in a 20-character box; text
  overflow rule (Advanced).
- **M5-F3 images:** a fixed image in each fit mode, and an Image field bound to an image element, changed live.
- **M5-F4 clock:** four clocks (count up M:SS, count down M:SS, count down SS.t, data-driven M:SS bound to a Number field
  updated by `updateAction`); the internal clocks checked at 0 s, 10 s and 65 s; the count-down clock also checked after a
  K1 kill and after a forced cold restore (declared checkpoint: exact elapsed time), and after kill → rebuild → wait 60 s
  → second kill (standby indicator *Exact* throughout, clock exact). The web-output check (opened 60 s after start, no
  flag, exact to the displayed unit) runs in M3 (D-031 (5)). **Moved here from M4.5's Done-when by D-060** (M4.5-S1
  lands before the rest of M5): with the data-driven clock's Number field linked to a running Show clock variable
  (format clock → number, whole seconds), the on-air clock shows the variable's value within 100 ms plus one frame of
  each displayed-second change and of each start, stop or set, and a re-take after time off air shows the variable's
  current value. The OES half ("Main Clock" linked to this clock) stays with M4.5-S2.
- **M5-F5 fields:** one field of each of the seven kinds with defaults, each bound to a property; the exported `schema` is
  checked field by field for the GDD type and default; changing each field through the API changes the right pixels.
- **M5-F6 animation:** In (two elements with different easing presets), Step 1, Step 2, Out; an update transition on a bound
  value; a custom action that jumps to Step 2 and one that sets a field; frames compared at 5 timeline points per segment;
  scrubber position frames equal played frames at the same time.
- **M5-F7 lower third (IDEA's M5 test):** bar + two bound text fields, In / Step 1 / Out, one custom action; also plays in the
  pinned ograf-server via its API (scripted).
- Editor behaviour tests: snap to grid and to safe guides; the reference image absent from the export; lock and hide in the
  Elements tree; a font whose `fsType` forbids embedding shows the warning; a coded graphic's design locked; an invalid
  package import shows the §3.4 error list.

Done when (macOS gate, D-031 (4)): M5-F1…F7 and the editor behaviour tests pass on the M2 Mac mini (macOS arm64, the
reference machine, D-020); CI builds and unit-tests all four lanes; every export validates against the v1 schema; Usopp's
review of the built Edit screens against UI rev 3 §3 has no open blocking findings. The hands-on Windows 11 and Linux
runs of M5-F1…F7 and the editor behaviour tests are M6 Windows/Linux gates, reported `pending (D-031)` until then.

### M6-Mac: Hardening, watchdog, recovery, soak, packaging on macOS arm64 = first air (D-018…D-022, D-031, D-060)
The macOS half of rev 4's M6, run on the M2 Mac mini (the binding reference machine, D-020; 8 GB RAM and macOS 27.2.x,
D-021). It comes after M4, M4.5-S1 and M5 and before M3 and M4.5-S2…S4 (D-031, D-060), so the first show has NDI,
Playout, Edit mode and Show variables with linked fields, but no web outputs and no scoreboard or file source. It slips
by M4.5-S1 (D-060). Windows and Linux keep building and passing their functional tests in CI; their timing,
recovery, soak and packaging work is M6 Windows/Linux (D-019). Tag `m6-mac`.

Tasks:
1. Recovery as specified (§2.13, §4.2): the full K1–K7 matrix with the recovery-probe fixture and the Basketball show on
   the M2 mini; the §2.13.6 tests except their web parts (M3, D-031 (3)), with case 3's clock pushed over the API and,
   from M4.5-S1, also linked to a Show clock variable (§2.13.6); each row of "Game clocks at first air" (§2.13.3a),
   the clock-variable row included, checked by kill → rebuild → second kill, with the flag
   and bound that section states; engine restart (R17).
2. Soak harness: 2 h at 1080p59.94; the scorebug's own clock driven by a **scripted show over the API** (D-031 (2),
   replacing rev 4's data-source replay): `startClock` / `stopClock` / `setClock` on a seeded, repeatable schedule of
   runs and stoppages (runs of 10 s to 3 min, stoppages of 5 to 60 s, a `setClock` at each period start), with ticker
   cycling and the frame-oracle fixture on a top layer; records Health every second, RSS of every process, swap use and
   memory-pressure state (D-021), and the receiver-side oracle (§5.5). **Allowed alternative (D-060):** the same
   seeded schedule driving a linked Show clock variable through the variable API (start / stop / set) instead of the
   scorebug's own clock; same soak bar, and the report says which way the clock was driven.
3. Format and load runs (§6.2) on the M2 mini: 30 minutes each of 1080p50, 2160p29.97, 2160p25, 2 channels and 4 channels
   (with standbys and previews). 2160p and 3–4 channels are judged by measurement against the D-021 memory gate; if they
   don't fit, Caleb decides per D-015 Q4 / R14, never a silent removal.
4. Copy diagnostics, log rotation, port-conflict flow, all error texts from UI.md checked except the web-output and
   data-source ones (checked in M3 and M4.5-S2…S4); the Show-variable and linked-field texts built in M4.5-S1 are
   checked here.
5. Packaging: macOS arm64 `.dmg` with the custom bundling (R6), **unsigned (ad-hoc signed) for first air** with the
   one-time Gatekeeper approval documented in the install steps (D-022); the signing + notarization steps are written and
   documented and are switched on at public release. NDI runtime detected, not bundled (E-011). Licence/NOTICE files
   (NDI EULA flow-down text, Chromium/CEF, IJG, OGraf, Barlow OFL). First launch opens the Output Setup wizard (IDEA §10,
   D-018).
6. Release workflow (tag → the macOS arm64 installer as an artifact). `osv-scanner` + `cargo deny` clean.
7. Reference hardware: the M2 Mac mini (D-020). The Mac Studio stays out of every timing gate (§5.7).

Done when: every IDEA §9 test passes on macOS arm64 at the M2 mini, with CI green on all four lanes, each reported with
its commit and evidence link per §6.2 (Windows and Linux timing rows `pending (D-019)`, web-output and data-source
(M4.5-S2…S4) checks `pending (D-031)`, never counted as passed): the conformance and pixel suites; the receiver-side
oracle; the 2-hour soak
on the M2 mini with the **mode A row** of §5.5 (zero repeats, skips, tears, key mismatches, timecode errors and
`slots_skipped`), RSS growth under 5 % after the first 10 minutes for every process, and no swap growth or
memory-pressure warning (D-021); the crash test (kill the active renderer mid-show, with an **Exact** standby) restores
output with the same graphics, steps, custom-action effects and running clocks, measured at an NDI receiver per
§2.13.1, within 2 s in 20 out of 20 runs on the M2 mini (target ≤ 500 ms); the kill → rebuild → second-kill cases
restore within the same bound with exactly the flagged shortfalls and no others; the K2–K6 runs meet their §2.13.5 fail
lines; the cold path's measured time is reported as best effort (D-015 Q1); CI produces the unsigned macOS arm64 `.dmg`,
which installs on a clean macOS arm64 machine or VM and on the M2 mini and passes the M4 show smoke (NDI). If the M2 mini
meets the soak bar only in mode B, those formats are marked *partial* per D-015 Q3.

### M3: Web outputs (after first air, D-031)
Built after M6-Mac, on top of Playout (M4) and Edit (M5), so it also picks up the web halves D-031 moved out of them.

Tasks:
1. `/out/<ch>/program|fill|key|preview` role pages (§2.10.2), with access scope and token handling; the wizard's and
   Settings → Outputs' Web output controls and the frame-lock note (UI.md §1.3), which M4 leaves out (D-031 (1)); web
   output rows in Outputs and Health, including per-page lag and flags.
2. Host protocol completion **for web pages**: revisioned snapshots and reconnect with `lastSeq` for a browser page,
   `TimeSync` and per-page lag for web pages in Health, the mirror-divergence counter for web mirrors. (The CEF-page side
   of `ts`, `TimeSync` and `serverNow()` is needed by M5's Designed time model and is in place by M5, §4.3; M1's host
   bus already carries it.)
3. *(Moved to M4 by D-031: port-in-use detection with "next free port", UI.md §1.5. The port is server-wide, shared by
   the API, Companion and every channel, so NDI-only first air needs it.)*
4. Tests: late-join (a second CEF page joins mid-show after play + 2 steps + update + 257 `addPoints`, and after a 2 s settle
   its pixels equal the program page's within tolerance); reconnect (kill the WS, actions continue, the page converges);
   the **web late-join clock test** and the per-page fidelity flags (§2.13.6, §2.13.3a);
   `/key` vs NDI KEY pixel test (R8); shaped/unshaped `/fill` vs NDI FILL; the §4.3 timestamp tests for web pages; the
   §2.14 authority and handoff tests with web pages as mirrors; "Send test pattern" reaches every web role.
5. `docs/how-to/obs.md` with a curl script that drives the EBU scoreboard through the API.
6. **Moved here by D-031** (run unchanged, now that web outputs exist):
   - from M4 (D-031 (1)): the wizard sets up a channel with Web + NDI from a clean profile, and the 30-step show
     (`docs/test-shows/basketball-show.md`, both runs) is checked on the web outputs at every checkpoint as well as NDI;
   - from M5 (D-031 (5)): M5-F1…F7 exports played on web outputs, pixel-compared as in M5; M5-F4's count-down clock in a
     web output opened 60 s after start (no flag, exact to the displayed unit);
   - from §2.13.6 (D-031 (3)): case 8 with a web output as the late page; the load-frontier edge test 1's web output
     opened at + 3 s; the web late-join and reconnect clock tests with the self-run, data-fed (pushed over the API) and
     Designed clocks.

Done when: an OBS Browser Source (current OBS release) on `/out/main/program` shows the EBU scoreboard with alpha over another
source, driven only by the documented curl script (load, play, score update, next step, custom action, stop); a browser tab
opened halfway through shows the same state without replaying animations (and, for self-timed third-party graphics, carries
the time-shortfall flag with its bound, §2.13.3a); every action that tab receives carries `ts`; the late-join, web late-join
clock, key pixel, timestamp and authority tests pass in CI; every item under "Moved here by D-031" passes.

### M3-R: Tablet remote page (D-062; after M3, before M4.5-S2)
A small touch page that the engine serves to a tablet on the show LAN: what is on air and cued per channel, big TAKE /
NEXT / OUT buttons by Take ID, clear layer, the Show-variable buttons from M4.5-S1 (score +N, clock start/stop/reset)
and the **program** monitor. It is option (b) of Robin's report `2026-12-09-noplayout-web-control` (card t_6969b4ee),
not the desktop UI in a browser. Until it ships, the interim is Companion's Web Buttons page with the S1 re-pointed
buttons (M4.5-S1 task 8). Tag `m3-r`.

**Depends on:** M3 (the engine serving its own pages on the API port, the access scope and token handling on every
route, web-page counts in Health; §2.10.2) and M4.5-S1 (the variable store, its API and the `/ws/events` variable
events). **Gates before any build card:** (1) Usopp's mockups, approved by Caleb, built from his questions on t_093443df
(who holds the tablet, whether a remote Take-ID TAKE moves the desk's selection, the touch guard on TAKE/OUT, buttons
built from the rundown or user-built, device targets); (2) the ADR package below, with Caleb's explicit OK on the
program-monitor change. Usopp's questions stay parked until Rayleigh schedules this slice.

**Not in this slice:** the full operator UI in a browser (one engine-wide selection and cue, a keyboard-first layout;
§2.10.2's pages are outputs, not an operator UI); multi-operator arbitration of any kind (locks, leases, per-channel
ownership, per-operator cue), revisited when a show needs two graphics operators on one engine (D-062); the **preview**
monitor on any LAN client (D-056/D-058; it stays loopback-only even after D-056 option A); user-built button pages;
RossTalk changes. Anything here that the mockups need becomes a new card, not scope creep.

**Engineering positions the ADRs start from** (Franky; they answer Usopp's questions 6–8 and are changed only through
the ADRs):
- **Credentials: paired devices, not the shared access key.** Pairing mints a **per-device remote token** with one of
  two classes, **Control** or **View only**, stored owner-only in the engine data folder (as the launch token, ADR
  0136), listed in Settings → Remote control with name and last seen, and revocable one by one or all at once. The gate
  admits a device token only on the remote page's route list (Control: the Take-ID take/next-step/out routes, clear
  layer, the S1 variable set/add/clock routes, `/ws/events`, the program monitor; View only: `/ws/events` and the
  program monitor). Everything else (settings, shows, import, library, token rotation, preview) refuses a device token
  with `403` and a plain message, on the server. The user access key (shared with Companion) never goes on a tablet, and
  the launch token stays loopback-only (`rebind.rs` `refuse`). The page and its monitor always need a device token. The
  rest of the API keeps the existing access setting, so with no access key set anyone on the LAN can still TAKE through
  the API exactly as today (§2.12); Settings says so in plain words rather than implying otherwise.
- **Pairing: QR or short code, one mechanism.** "Pair a device" on the Mac issues a one-time **pairing grant** (single
  use, about 5 minutes, a few wrong tries burn it, issued only from loopback). The QR carries the grant in the URL
  **fragment** (`#pair=…`, never sent in a request line or written to a log); the same grant shown as a short code can
  be typed on the page's sign-in screen. The page exchanges the grant once for its device token. The QR's host is the
  Mac's `.local` name where it resolves, with the IP as fallback (DHCP moves break IP links).
- **Token in the browser:** the device token is kept in `localStorage` for the engine's origin so a reload (the iPad
  recovery path below) and a Home Screen icon stay paired. This is deliberately different from the launch token, which
  never goes to browser storage (`web/ui/lib/app.ts`); a device token is scoped and revocable.
- **Stale means disconnected, loudly; device sockets heartbeat every second.** Today `/ws/events` sends `heartbeat` only
  after **5 s** with no other frame (`http/events.rs`; ADR 0128 §5, ADR 0137), and its 1 s Health tick sends a frame
  only when Health changed, so an idle healthy socket can be silent for 5 s. Package B therefore gives sockets opened
  with a **device token** a **1 s** idle heartbeat (same frame and rules as ADR 0137: the socket's own last-sent
  revision, never ahead of queued frames, never advancing `since`); the desktop UI's sockets keep 5 s and its 15 s
  reconnect rule unchanged. No frame for **3 s** (two missed heartbeats plus margin) → a full-screen "disconnected"
  state: tally greyed, every button disabled (the page never fires blind and never shows stale tally as live), one big
  Reconnect. The ADR starts from 1 s / 3 s rather than keeping 5 s and raising the threshold to about 11 s, because 11 s
  of possibly stale tally next to a TAKE button is too long for an on-air remote; the cost is one small frame a second
  per tablet and a per-socket interval in `events.rs`. This 3 s is the number Usopp's question 7 asks for. On return
  from background (`visibilitychange`/`pageshow`) or a socket still CONNECTING after **5 s**, the page **reloads
  itself** and resumes from the snapshot (ADR 0128/0129) with its stored token. This covers WebKit bug 308073 (iPadOS
  26.3: after a background resume `new WebSocket()` stays CONNECTING; HTTP fetch still works).
- **Sign-out:** revoking a device, or "Sign out all remotes", closes its sockets with policy code 1008 within 1 s (as
  ADR 0136 §3 does for launch-token sockets) and the page shows "This remote was signed out, pair again". Rotating the
  launch token (D-054) or the user access key does **not** sign remotes out. Setting the access scope to "this computer
  only" does, and the page says why.
- **Program monitor over the LAN (reverses review probe D, `http/api_tests/monitor_access.rs`, for program only):** a
  device token may open `/ws/monitor/<ch>/program`; preview stays loopback plus launch token. At most **4** LAN monitor
  sockets at once (each ≈ 2.4 Mbit/s, ADR 0013), refused past that with a plain message. Extra viewers cost relay sends
  only, never renderer work (`monitor.rs`), which the acceptance run checks under load.
- **Host name:** `host_allowed` re-reads the OS host name when it refuses one (today it is read once at start,
  `os_host_name()` `OnceLock`), so a `.local` URL survives a host-name change, as noComms' late-address fix did.

**ADRs** (one PR with the slice; numbers **0190–0195** reserved, taking the next free block at build time if any is
taken and saying why on the card): LAN program monitor and the socket cap (reverses probe D for program only; **needs
Caleb's explicit OK before package B starts**); remote device credentials, classes, pairing grants, revocation and their
gate rules (amends §2.12); the remote page's serving, browser storage, the 1 s device-socket heartbeat (amends ADR
0137's 5 s for device-token sockets only), stale/reload behaviour and selection semantics; the HTTPS option if Caleb
picks it.
**Show-variable group and display order (D-066; ADR 0183, proposed in the D-066 plan PR, amends ADR 0171).** Each Show
variable gets a `group`, **Game**, **Home** or **Away** (default Game), so the remote lays out a clock/game block and
two mirrored team panels by itself, with no hand-built page. Display order already exists: the variable list's order
(ADR 0171; reordered through ADR 0172's PATCH), so no second order field is added. Within Home and Away, the n-th
variable of one group sits opposite the n-th of the other. The field, its migration (the next show schema version), the
API and the desk's group picker are built in package B/C; how the panels look is Usopp's mockup. Usopp's input for the
mockup round also includes Robin's layout notes and stills 06/07 from `2026-12-14-vizrt-trio-webinar-fit` (Viz Arc's
scorebug panel as the comparable).

Tasks:
1. **Package A, ADRs** (above), plus the open decisions put to Caleb in plain words with the mockups: whether a remote
   Take-ID TAKE moves the desk's selection (today's `takeid/{n}/take` does, like Companion and RossTalk `FOCUS`; a take
   that leaves the selection alone is a small selector change, and if the remote gets it, Companion either changes too
   or the difference is documented), and HTTP-only or the HTTPS option (below).
2. **Package B, engine:** the Show-variable `group` field (ADR 0183: schema migration with every existing variable in
   Game, API create/PATCH and events, a refused unknown group); device-token store, classes and gate rules; pairing grants (issue, exchange, expiry, burn on
   wrong tries, rate limit per source); revoke and sign-out with socket close; program-monitor admission and the cap;
   the 1 s idle heartbeat on device-token `/ws/events` sockets (a per-socket interval; others keep 5 s); the host-name
   re-read; serving the built remote page from the engine (one new entry under `web/`, built with the existing vite
   setup, served on the M3 page path); Health "Remote pages" (connected devices, class, last seen) next to M3's web-page
   counts, and the device name on the existing remote-command line. Logged with source address and device name, never a
   token or code: pairing, every refused pairing (wrong, expired, reused), revoke, and every device-token refusal by
   route. OpenAPI and wire fixtures for the new routes.
3. **Package C, page and Settings (to Usopp's approved mockups):** the remote page (tally and cued per channel, Take-ID
   buttons, clear layer, variable buttons and clock laid out by the variables' groups (ADR 0183), program monitor with its measured-latency caption, sign-in by code,
   the disconnected and signed-out states, reload recovery), reusing the UI's revision-ordered store and wire types
   rather than a second client; Settings → Remote control (on/off, Pair a device with QR and code, device list with
   class/last seen/revoke, sign out all, a plain-words note on plain HTTP and on the API's own access setting, and the
   iPad setup note: **Auto-Lock → Never, or Guided Access**, because Screen Wake Lock needs HTTPS); Copy buttons hidden
   on the remote (Async Clipboard needs HTTPS). `docs/how-to/remote-page.md`: pairing, Home Screen icon,
   Auto-Lock/Guided Access, Wi-Fi and network notes (an IT-owned production VLAN may need a ticket to admit a tablet),
   what plain HTTP exposes.
4. **Tests:** API tests on a real LAN address like `monitor_access.rs` for every credential rule (each class on each
   route, preview always refused, cap, revoked token, expired/reused/wrong grant, scope change); an events test that an
   idle device-token socket gets a `heartbeat` within 1.5 s and again at most 1.5 s after each frame, while a
   launch-token socket still waits 5 s (as `api_tests/events.rs` does today); a Playwright **WebKit** test of the page
   against a real engine (`playwright` is already pinned in `web/`): pair by fragment and by code, TAKE/OUT and +2 reach
   the engine, an idle page stays connected for 60 s with no false disconnect, the engine's frames stopped with the
   socket held open → disconnected within 3 s with buttons disabled, socket held in CONNECTING → reload → paired again,
   revoke → signed-out screen.
5. **Package D, acceptance kit:** an M3-R kit folder and data folder on the M2 mini (never the live setup), with an iPad
   row Caleb runs.

Done when: (1) on the mini, Pair a device → an iPad (current iPadOS Safari) scans the QR and lands on the remote page as
Control; a second device pairs as View only by typed code; an expired, reused or wrong code is refused with a plain
message and logged with its source; (2) from the iPad, TAKE, NEXT and OUT by Take ID, clear layer, Home score +2 and
Game clock start/stop each show on NDI, in the desk UI's tally and in Health with the device name, and the iPad's tally
and variable values match the desk within 250 ms of each change; the View-only device has no write buttons and its write
requests get `403`; (3) the program monitor plays per channel, preview from a device gets `403`, a fifth LAN monitor
socket is refused, and the measured monitor delay over the mini's Wi-Fi (median and p95) is recorded and used in the
caption; (4) an idle, healthy page shows no disconnected state over 10 minutes; engine stopped, Wi-Fi cut, or Safari
backgrounded for 2 minutes → within 3 s the page shows disconnected with every button disabled, and on return it is back
and still paired within 10 s by itself or with one Reconnect tap, on a real iPad; (5) revoke and "sign out all" close
the device's page to the signed-out screen within 1 s; a launch-token rotation leaves remotes signed in; (6) a `.local`
URL keeps working after the Mac's host name changes, and an IP URL works; (7) the 10-minute 1080p59.94 D-038 row on the
mini (Aqua session, noComms running, D-053) with the iPad showing both program monitors meets the D-038 bar and is no
worse than the same row without it; (8) fmt, clippy `-D warnings` (macOS and the Windows target), core tests, web
check/test/build, the WebKit test and all four CI lanes green on the PR; Usopp's visual and wording review of the page
and the Settings panel has no open blocking findings. M6 Windows/Linux re-runs rows 2–5 on its Windows and Linux
engines.

**HTTPS option (Caleb picks when the slice is scheduled; not in the Done-when above).** Plain HTTP means the device
token and every command cross the Wi-Fi in clear: anyone who can capture the traffic can copy a device token and use it
until it is revoked. That matches Companion, vMix and RossTalk today and is acceptable on a closed production VLAN, weak
on shared or venue Wi-Fi. The option serves the remote page over HTTPS from a local CA the iPad trusts through an
installed profile (noComms' certificate path is the precedent). It brings Wake Lock, Copy and a Home Screen app that
behaves, and takes the token out of the clear; it costs a certificate story on every show Mac, one more build card and a
Caleb session per iPad to install the profile. Default if Caleb does not pick it: HTTP, with the risk stated in Settings
and the how-to.

Size (Franky's estimate, replacing Robin's "medium"): **medium-large**, about 4–5 cards including review, roughly 1.5×
M4.5-S2. Package A is one card; B is one large card (the device-credential class, pairing grants and their gate rules
are most of the work, and Robin's "medium" assumed handing out the existing access key instead); C is one to two cards;
D plus review is one card and one Caleb iPad session. The 1 s device-socket heartbeat is a few lines and one test inside
package B and does not change the size. Roughly a week of build-and-review time after the mockups are approved; the
mockup round (Usopp, then Caleb's approval) comes first. The HTTPS option adds one card and the profile-install session.
If M3 lands without engine-served pages or per-route access handling as §2.10.2 specifies, package B grows by that much.

### M4.5 (the rest): Data sources S2–S4 (D-008, D-011, D-059, D-060; after first air, M3 and M3-R, D-031, D-062)
D-060 splits M4.5 into four slices. **M4.5-S1** (variable store, Show variables, linked fields) has its own section
before M5 and is built before first air. This section is the rest, in build order **S2 → S3 → S4**, after M3 and M3-R
(D-062) and before M6 Windows/Linux, unless Caleb re-orders them. Every rev 4 M4.5 task and Done-when item is kept and
assigned to a slice
below. The M5-F4 data-driven clock check is split: its OES half ("Main Clock" linked to that clock) stays in S2, and a
Show-variable version is now in M5's acceptance (M5-F4), because S1 lands before the rest of M5. S2–S4
build on S1's store, links, coalescer and effective-data function; they do not rebuild them.

#### M4.5-S2: OES, native (D-011, D-013, D-066)
**Before S2 (D-066):** the shared source layer is extracted first as its own card (task 0), into the home ADR 0182
settles, and S2's tasks 1, 2 and 4 then build on it instead of writing those parts from scratch. D-066 (2) rules out a
second, independent port: if Caleb rejects ADR 0182's home, S2 pauses until a superseding ADR gives another shared
mechanism or Caleb decides otherwise (ADR 0182 "Rollback").
Tasks:
0. (D-066, ADR 0182) **Shared source layer extraction:** move clockBurn's framing, OES decoder, transports and `.cbclk`
   capture/replay into the shared crates (ADR 0182's home, Apache-2.0), with clockBurn switched over to them in the same
   step and its own gates green (its OES tests and real-capture counts unchanged, its frame-accurate arrival timestamps
   still taken in-process). Adds the common field-update type and the injectable clock (ADR 0182). One build card in
   the shared home plus one in clockBurn, each with a review card.
1. (rev 4 task 1) `noplayout-datasource`: transports (serial, tcp-dial, tcp-listen, udp receive incl. multicast and
   serial-to-UDP bridges, replay), per-peer framers, states and backoff, raw ring (200 messages), health counters; unit
   tests incl. the two-sender interleaved-UDP test with frames split across datagrams. From the shared layer: its
   transports plus what they lack (`tcp-listen`, multicast, accept-from), bridged into the engine's runtime.
2. (rev 4 task 2, first half) The capture format and the `replay` transport (§2.8), which the decoder conformance test
   and the corpus need: the shared `.cbclk` v1 (ADR 0182) instead of rev 4's `.npcap`, with the recorder's redaction
   step. The `noplayout-capture` CLI is S4.
3. (rev 4 task 3) Decoder plug-in contract: `trait Decoder` (with the arrival time, §2.8), static registry with one cargo
   feature per decoder, the shared decoder conformance test (every registered decoder must ship captures + a golden
   timeline), `catch_unwind` isolation, and `docs/how-to/add-a-decoder.md` (the checklist from §2.8).
4. (rev 4 task 4, corrected by D-066) `noplayout-decoder-oes`: an adapter over the shared OES decoder (§2.8 "OES in
   v1": checksum checked and failures counted, the verified `(type, length)` table, the stop bit as a debounced `Clock
   running` field). S2 extends the shared decoder from clock fields to **every field** of every layout (the gap in §2.8),
   from `protocol.py`'s offsets checked against clockBurn's reference and the real captures, so clockBurn gets the same
   fields for free. Capture-based timeline tests.
5. (rev 4 task 5, the part S1 did not build) Feed variables in the variable store (a decoder's fields become
   `<source>.<field>` variables); override semantics for feed links (MANUAL until "Back to live"); hold-on-loss with the
   amber "source lost" light (D-009); per-computer connection settings vs show-saved links (D-009); data-source API
   routes; `/ws/events` `datasource` events. The **to number** and **value map** formats (§2.8 "Formats").
6. (rev 4 task 6, the part S2 needs to be usable) UI: the Add data source dialog for OES with its live check and the
   source's card in Data sources; linked/manual fields (Live from, MANUAL, ↺ Back to live), source banners and DATA
   lights (UI.md §2.8 and rev 5); Health data section; the "Not set up on this computer" flow. The rest of UI.md §5 is S4.
7. (rev 4 task 7, extended by D-066) Fixtures (§2.8 "Test corpus"): clockBurn's real captures (three baseball streams,
   the football frame, the field-hockey `.cbclk`; neutral names, `.cbclk` header redacted) with clockBurn's expected
   counts and golden field timelines; the D-013 simulator corpus **regenerated** with Outputs, a valid checksum, the
   vendor lengths and both stop-bit states, labelled synthetic; the unchanged M0 vectors as a negative case with
   §2.8's per-file table asserted as separate counters (19 checksum-valid lines listed, 14 accepted, and under the
   parser's checksum-first order 2,141 bad checksum and 5 unknown layout: the five 42-byte volleyball checksum passes).
   `fixtures/oes/README.md` updated to match (its "byte for byte against every vector here" line now means
   the regenerated vectors and the real captures). STATUS.md states the remaining limitation (§2.8).
8. (rev 4 task 9) Designed graphics (M5) on data: links apply to any graphic's schema, so a Designed graphic's fields
   link to OES variables with no editor change, as they already link to Show variables from S1.

Done when: the **real captures** and the regenerated corpus, replayed through **each transport** (serial over a pty pair
on Linux, TCP dial and listen, UDP including a two-sender interleave with frames split across datagrams), produce exactly
the golden field timelines and the expected frame counts (real baseball `frames_ok = 52,387` with no bad checksum; field
hockey 1,196 frames; the M0 vectors' exact per-file counters from §2.8's table, totals 2,141 bad checksum, 5 unknown
layout, 14 ok), and the field-hockey capture's `Clock
running` field follows clockBurn's asserted stop/run timeline (stopped at 11:58, running, stopped at 11:43, running); with a capture driving a scorebug, "Main Clock → Game clock" updates the
on-air graphic within 100 ms plus one frame of the message, and the same holds for M5-F4's data-driven clock linked to
"Main Clock"; a manual override survives the next 100 source messages and "Back to live" restores it; stopping the
stream holds every field at its last value and turns the light amber within the Quiet timeout; on real hardware, pulling
the USB serial adapter shows Lost within 1 s and replugging it recovers without a restart; a show saved on one computer
opens on another with its links intact and its source marked "Not set up on this computer"; the OES PR's diff outside
`crates/noplayout-decoder-oes/` and the shared crates is limited to the registry line, the feature line, docs and
STATUS.md (the plug-in boundary holds); clockBurn's gates are green on the shared-crate revision noPlayout pins; OES
scores arriving as space-padded text reach an integer field through **to number**, and a value map
turns OES possession and bonus values into the values the scorebug's fields expect. Tag `m4.5-s2` if S2 merges on its
own.

Size: about 2–3 build cards (transports + capture format + plug-in contract, OES decoder, feed/override + its UI) plus a
review card, plus task 0's two build cards and their reviews. With the shared layer, the transport and capture card
shrinks to the missing pieces and the bridge; extending the decoder to every field is new work either way, so S2 as a
whole is about the same size, and clockBurn stops carrying a second copy. A later decoder (Daktronics AS5000 next,
D-010) is one card plus its capture.

#### M4.5-S3: File sources (D-059 moves them from "later" into scope) and the network variable feed (D-066)
Tasks:
1. `trait Poller` (§2.8, "File sources"), run on a timer by the same framework, feeding the variable store, links,
   override, hold-on-loss and health paths; its docs page and the in-repo test poller (a local-file JSON poller).
2. File pollers for **JSON, XML, CSV and XLSX**: each turns a file into variables (a path or column per variable, picked
   in the Add dialog); the file path is per computer, like a serial port (D-009). The XML and XLSX parser crates are
   picked, licence-checked and pinned in S3 with an ADR (§3 has no pins for them yet).
3. States for a file source in the existing words (Waiting, Receiving, Quiet, Lost for a missing or unreadable file,
   DecodeErrors for a file that no longer parses), holding every linked field at its last value (D-009).
4. UI: file sources in the Add data source dialog and their cards in Data sources (UI.md rev 5 §5.6/§5.7).
5. (D-066) **Network variable feed** source kind (§2.8 "Network variable feed"): the third plug-in kind, its ADR (wire,
   hello/version, time handling, `absent`, trust; production rail 4), a per-computer connection, the same states and
   hold rules, a test publisher in-repo, and a reference publisher spec page clockBurn implements against (clockBurn's
   OCR publisher itself is clockBurn work, D-066 (5)). UI: the feed in the Add data source dialog and its card, to
   Usopp's wording.

Done when: each of the four pollers reads a committed fixture file into the expected variables; changing the file
updates a linked on-air field within its poll interval plus 100 ms and one frame; deleting, locking or corrupting the
file holds every linked field at its last value and shows the source state in plain words, and restoring the file
recovers without a restart; a show opened on a computer without the file's path shows "Not set up on this computer";
adding the four pollers changes nothing in transports, decoders, the store, links or the API (the plug-in boundary
holds). **Feed:** the test publisher's value reaches a linked on-air field within 100 ms plus one frame of its arrival,
with the field's capture time equal to arrival minus the publisher's stated age; stopping the publisher's frames gives
Quiet within the timeout, closing its socket gives Lost within 1 s, and an `absent` field holds its last value, each
with every linked field held and the light amber; restarting the publisher recovers without an engine restart; an
unknown field id or a value of the wrong kind is refused and logged, never shown; adding the feed kind changes nothing
in decoders, pollers, the store or links. Tag `m4.5-s3` if S3 merges on its own. HTTP JSON poll and Google Sheets stay
deferred (§2.8).

Size: about 1–2 build cards plus a review card for the pollers, and one build card plus a review card for the feed (S–M).

#### M4.5-S4: The rest of Data sources
Tasks:
1. (rev 4 task 6, the rest) UI per UI.md §5 (Data sources screen in full, Values, Raw data, item-first Mapping), with
   rev 5's changes.
2. (rev 4 task 2, second half) `noplayout-capture` CLI (record from any transport; `--info` summary).
3. (rev 4 task 8) **OES soak (D-031 (2)).** M6-Mac's 2-hour soak runs before any feed exists, so M4.5 adds its own
   shorter soak with live OES data: 30 minutes at 1080p59.94 on the M2 mini with the Basketball on-air set, the
   scorebug's `gameClock` (and shot clock) fed live from OES (the regenerated synthetic basketball stream, §2.8, streaming
   in real time through the serial and the UDP transport, or a real console when one is connected), the ticker cycling and the frame-oracle
   fixture on a top layer, recording Health, data-source counters and RSS as M6-Mac's soak does.
4. (D-066) **Source switching with optional auto-fallback** (§2.8 "Source switching and fallback"): switched variables,
   their ADR (state machine: primary live → primary Lost for the hold time → fallback live; forced Manual; the engine's
   position starts from **no automatic return** to the primary, so two sources that disagree by a second cannot make
   the graphic flap: the operator returns it, or the ADR adds an opt-in return after the primary has been Receiving for
   a hold time), API routes and events for the choice and the live source, saved with the show, and the source badge on
   the desk and the M3-R remote (Usopp's wording and look).
5. (D-066) **"What will this item show"** (Vizrt's resolved preview / Playout Resolver): for a selected item, every
   linked field with the value the effective-data function would send now, its variable, format and live source, read
   from the one effective-data function (never a second resolver). Plus a **pre-air check** (on demand, and on show
   open), judged **per linked field from that field's own availability**, never from connection or socket health
   alone. It lists, by item and field, in plain words, two kinds kept apart:
   - **No live value** (a problem): the source is Not set up on this computer, Waiting, Quiet or Lost; **or** the
     source is connected and heartbeating but the linked field itself is `absent` (a network-feed publisher
     withholding a reading, §2.8 "State per field"); or a switched variable whose currently selected source has no
     live value by these rules.
   - **Live, but not from the primary** (an advisory): a switched variable on its fallback while that fallback is
     live, or on forced Manual. It names the source actually in use; it is not reported as a missing value.
   It warns; it never blocks a TAKE. Layout and words are Usopp's.

Done when: the screens pass Usopp's review against UI.md §5 and rev 5 with no open blocking findings; a capture recorded
with `noplayout-capture` from each transport replays to the same field timeline; the 30-minute OES soak (task 3) on the
M2 mini meets the soak bar of M6-Mac (the mode A row of §5.5, RSS growth under 5 % after the first 10 minutes, no swap
growth, D-021) with no data-source drop or decode error and the on-air clock never later than the OES stream by more
than S2's 100 ms plus one frame bound; with `Shot clock` switched to OES and falling back to the S3 test feed after a
2 s Lost hold, unplugging the OES transport moves the on-air shot clock to the feed within the hold time plus 100 ms and
one frame, the badge shows the feed, and nothing returns to OES until the operator does it; forced Manual holds the
value against both sources; the switched state survives an engine restart and a show reopen; the resolved-values view
matches, field for field, what the next TAKE sends (checked against the effective-data function's output in a test);
and in a fixture show the pre-air check lists as **no live value** exactly the unplugged and not-set-up sources'
fields **and** a field the S3 test publisher marks `absent` while its connection stays up and its heartbeat keeps
arriving (socket healthy, so a socket-level check would pass it), lists the fallen-back (on a live fallback) and
forced-Manual switched variables separately as **advisories** naming the source in use, and drops the absent field
from the list once the publisher sends it `ok` again. Tag `m4.5`
(M4.5 complete).

Size: about 2 build cards (UI, capture CLI + soak) plus a review card, plus one build card for switching and fallback
(M) and one for the resolved view and pre-air check (S), each with a review card.

### M4.6: Data integration, rosters and replication (D-066 (4); after M4.5, order against M6 Windows/Linux open)
Caleb (D-066): noPlayout ingests from **any** data source: StatCrew XML (in use today), Sidearm, Excel, CSV and others.
M4.5 makes a value from a source into a **scalar variable** (`Stats.Home score`); a graphic about *a player* needs a
**record** (name, number, position, stats) picked by context (which jersey, which team). M4.6 adds that layer, the
equivalent of Viz Trio's college-sports middleware and Ross DataLinq Keys / `%relid%` (Robin,
`2026-12-14-vizrt-trio-webinar-fit` P6), inside the engine. The store stays the engine's (D-059); no hub service
(deferred, D-066 (2)).

**What S3 already covers, so nothing is built twice.** S3 owns reading: the `Poller` framework and timer, file paths per
computer, JSON/XML/CSV/XLSX parsing with the crates its ADR pins, the file states (Waiting…DecodeErrors), hold-on-loss
and the Add dialog's path picker. M4.6 builds on those and adds no second file reader, parser, timer or state model. What
M4.6 adds: (1) **entity output** from a poller: a poller may return records (`Vec<EntityUpdate>` beside its
`FieldUpdate`s) through the same framework; (2) **mapping profiles** that turn one vendor's file layout into entities
and fields (StatCrew game XML, Sidearm, a generic CSV/XLSX column map), each a plug-in with a committed sample file and
golden output, like a decoder; (3) the roster store, links, replication, slots and the data desk below. A source like
OES stays scalar-only; the network feed (S3) can carry entities later if a publisher needs it (not in scope).

**Prerequisites (split).** Ingest, tasks 1–3 (ADRs, entities in the store, mapping profiles), needs only M4.5-S3's
`Poller` framework and parsers; tasks 5–7 build on task 2's entities. Task 4 and the Done-when need M4.5-S4 as well:
task 4's link paths must show in S4's resolved-values view and pre-air check, and the Done-when checks both. M4.6
therefore cannot close before S4 does, whatever its order against M6 Windows/Linux.

Tasks:
1. **ADRs (first card):** the entity model (team → roster of players keyed by provider id, with jersey as the
   operator-facing key and its fallback; officials and standings left out until a show needs them), how a show stores
   rosters (imported records saved with the show so a show opens offline, refreshed from the source while connected,
   manual edits kept as overrides with "Back to source", as feed overrides are); context-keyed link paths; Take-ID
   replication; slot instances; and the mapping-profile plug-in contract. Plus Robin's confirmation of which StatCrew
   and Sidearm outputs Caleb's venues actually produce, from sample files Caleb supplies (D-066; Robin's P6 caveat). No
   vendor sample, licensed schema or venue data is committed without Caleb's OK; samples are scrubbed to fixture names.
2. **Entities in the store:** roster entities beside variables, owned by the Playout actor (D-059), with revisions,
   API routes and `/ws/events` events; the importer path from a poller; the "no live source" rules of D-009 apply per
   roster (hold last records, amber light).
3. **Mapping profiles:** StatCrew game XML (in use today; rosters and live game stats), CSV and XLSX by column map
   (S3's parsers; Excel exports and hand-kept lists), and Sidearm once task 1 has its format; each with committed sample
   files, golden entity output and the "unknown layout" path. Adding a profile is one plug-in plus its sample, like a
   decoder.
4. **Context-keyed link paths:** a link may name a record field through a context variable, e.g.
   `Roster.Home.player[Show.Home.Selected jersey].Name`, resolved by the one effective-data function, so S4's resolved
   view and pre-air check show it (a missing jersey is listed, never sent as blank by surprise).
5. **Take-ID replication** (Trio "page = base + jersey", Ross `%relid%`): one template item with a base Take ID
   (e.g. 6800) answers Take IDs `base + jersey` (6807 = Home #7) by cueing that item with the record keyed to the jersey
   bound. It keeps D-005's uniqueness: the engine reserves the replicated range against other items, refuses (409) an
   overlap, and `takeId → item` resolves the range. The ADR settles the gotchas: `0` and `00` are different jerseys in
   college sports but the same in `base + 2 digits`, three-digit jerseys, the `u16` ceiling, and what Companion's
   buttons show.
6. **Slot-instance graphics** (lineups, subs): a graphic declares slots (TEAM, PLAYER×5); an **instance** binds each
   slot to a record and is saved with the show, can be cued and taken like an item, and follows the record when the
   roster refreshes (Trio's "instance is up to date").
7. **Data desk page** (a second browser page class, beside M3-R's remote): roster lists, slot binding, stored instances,
   run by a stats person or producer without touching the cue. Content edits go through the same revisioned API
   (`If-Match`), so it cannot fight the operator. **Usopp designs it first**; this task is built to his approved mockup
   and waits for it (his design round comes later, not now).

Done when: each mapping profile turns its committed sample into exactly the golden entities; a changed StatCrew file
updates a linked on-air player field within its poll interval plus 100 ms and one frame; with the source removed every
roster holds its last records and shows amber, and a show opened offline still has them; a manual edit survives the next
refresh and "Back to source" restores it; `6807` cues the Home #7 record through the template item while Take ID
uniqueness still holds (an overlapping item is refused with the clash named), and `0`/`00` follow the ADR; a lineup
instance with six slots bound takes to air and follows a roster refresh; the resolved view and pre-air check list a
missing jersey; the data desk passes Usopp's review; adding a mapping profile changes nothing outside its crate but the
registry and feature lines. Tag `m4.6`.

Size (Franky's estimate): **L, about 9 build cards plus reviews**: ADRs 1, entities in the store 1, mapping profiles 2
(StatCrew + CSV/XLSX, then Sidearm), context links 1, replication 1, slot instances 1, data desk 2 (after Usopp's
mockups). Roughly the size of M4.5-S2…S4 together. Usopp's mockup round and Robin's feed confirmation run in
parallel with M4.5, so neither gates M4.6's first card.

**Order against M6 Windows/Linux (open, for Caleb: "M4.6 first" or "M6 first").** This plan **proposes** M4.6
**before** M6 Windows/Linux; nothing is scheduled until Caleb picks. For: the M2 mini
on macOS is the only air machine (M6-Mac); M4.6 is what shows use next (rosters and player graphics from StatCrew today),
and M6 Windows/Linux can then test everything once, rosters and data desk included, instead of re-running its checks
after M4.6. Against: M6 Windows/Linux is the gate for any Windows or Linux deployment (D-019), and every milestone
added before it makes that platform pass larger. If a Windows or Linux machine is meant to air a show before M4.6 would
finish, M6 Windows/Linux should go first.

### M6 Windows/Linux: the rest of M6 (after M3, M3-R, M4.5, and M4.6 if "M4.6 first"; D-018, D-019, D-031, D-062, D-066)
Rev 4's M6, for every platform, once web outputs (M3), the tablet remote page (M3-R) and data sources (M4.5) exist; if
Caleb picks "M4.6 first", its rosters, replication and data desk are re-run here like M3's and M4.5's additions.
Everything M6-Mac proved on the M2 mini stays proven; this milestone adds the Windows 11, Linux and macOS x86_64 halves
and re-runs on macOS what M3, M3-R and M4.5 added (M3-R's Done-when rows 2–5 on each engine). It must pass before any
Windows or Linux deployment (D-019). Tag `m6`.

Tasks:
1. Recovery as specified (§2.13, §4.2): the full K1–K7 matrix with the recovery-probe fixture and the Basketball show, on
   each reference machine; the §2.13.6 tests including their web parts (M3); engine restart (R17).
2. Soak harness on the reference PC: 2 h at 1080p59.94, scorebug clock running (data-source replay feeding it, available
   from M4.5-S2) + ticker cycling + the frame-oracle fixture on a top layer; records Health every second, RSS of every
   process, and the receiver-side oracle (§5.5).
3. Format and load runs (§6.2): 30 minutes each of 1080p50, 2160p29.97, 2160p25, 2 channels and 4 channels (with standbys and
   previews) on the reference PC and the named Linux box; every format 10 minutes on Linux.
4. Copy diagnostics, log rotation, port-conflict flow, all error texts from UI.md checked, including the web-output and
   data-source texts, on every OS.
5. Packaging: Windows NSIS (and MSI if WiX works on CI), macOS `.dmg` for x86_64 next to M6-Mac's arm64 build, Linux
   AppImage + `.deb` (`avahi-daemon`/`libavahi-client3` as dependencies for NDI). NDI runtime detected, not bundled
   (E-011). Licence/NOTICE files as in M6-Mac. Developer ID signing and notarization of the macOS builds come with the
   public release (D-022) and need Caleb's credentials (an approval item).
6. Release workflow (tag → installers for every lane as artifacts). `osv-scanner` + `cargo deny` clean.
7. Reference hardware named by Caleb before the soak (IDEA: a mid-range Windows PC with a discrete GPU), plus the Linux box
   for §6.2 (Q6).
8. Hands-on Windows 11 and Linux checks deferred by D-017 and D-031 (4): the real-desktop smoke screenshots, and M5-F1…F7
   plus the editor behaviour tests on each.

Done when: every IDEA §9 test passes, each reported with its commit and evidence link per §6.2 (skipped and unexercised checks
listed as such, never as passed): the conformance and pixel suites; the receiver-side oracle; the 2-hour soak on both
reference machines with the **mode A row** of §5.5 (zero repeats, skips, tears, key mismatches, timecode errors and
`slots_skipped`) and RSS growth under 5 % after the first 10 minutes for every process (the M2 mini's run is M6-Mac's);
the crash test (kill the active
renderer mid-show, with an **Exact** standby) restores output with the same graphics, steps, custom-action effects and
running clocks, measured at an NDI receiver per §2.13.1, within 2 s in 20 out of 20 runs on each reference machine (target
≤ 500 ms); the kill → rebuild → second-kill cases restore within the same bound with exactly the flagged shortfalls and no
others; the K2–K6 runs meet their §2.13.5 fail lines; the cold path's measured time is reported as best effort (D-015 Q1);
installers are produced by CI for
Windows x64, macOS arm64 and x86_64, and Linux x86_64, and each installs on a clean machine or VM and passes the M4 show
smoke, now including its web half (M3). A reference machine that meets the soak bar only in mode B has those formats
marked *partial* per D-015 Q3. Every row M6-Mac reported `pending (D-019)` or `pending (D-031)` is now passed, or carries
a Caleb-approved deferral (D-nnn).

### Spikes (measure before building on them)
| ID | Question | When | Output |
|---|---|---|---|
| S1a | Paint-level pacing, A vs B, per OS, 59.94 and 50 (oracle on dumps) | M1 | provisional per-OS mode (§5.6) |
| S1b | Receiver-level pacing, final mode, all 8 formats | M2 | final ADR with the §5.5 rows per OS |
| S2 | `on_paint` copy + conversion cost at 1080p/2160p | M1–M2 | numbers vs the 8 ms budget (R2/R3) |
| S3 | Monitor JPEG + IPC cost, 4 channels × 2 sources | M2 | CPU %, latency; go/no-go for raw fallback |
| S4 | Linux CEF OSR under Xvfb, Wayland and `--ozone-platform=headless` | M0–M1 | CI and desktop flags |
| S5 | macOS renderer helper layout from a dev tree and inside the app bundle | M0, M6-Mac | xtask bundling |
| S6 | Ctrl+Space and other OS-grabbed keys per OS, as seen by the Tauri webview | M4 | hotkey warning table (R16) |
| S7a | Recovery at paint level, K1–K4 incl. K2g + cold path, Basketball on-air set, per OS; kill → rebuild → second kill; paint probe (`invalidate` under external begin-frame) and static-scene control | M1 | per-stage times vs §2.13.5, eligibility and flag results, probe answer times; gate for M2 |
| S7b | Recovery at an NDI receiver, K1–K6, K5 slow and stuck (recycle + receiver reconnect time) | M2 | same, end to end |
| S8 | iceoryx2 0.10.1 vs own ring for 8 MB paints (copies, blocking, `kill -9` cleanup) per OS | M1 | E-042 final choice (R22) |
| S9 | Virtual-time replay for third-party graphics' clocks (DevTools `Emulation.setVirtualTimePolicy`) | M4 (optional) | adopt only if real time resumes cleanly; otherwise the §2.13.3a limitation stands as approved (D-015 Q2); if adopted, `replayed-timed` copies count as exact |

Order inside M1 (breaks rev 1's S1 ↔ M2 loop, F10): renderer ring writer → output clock + selector (no NDI) → oracle →
S1a/S7a. Nothing in M1 depends on an M2 task, and nothing in M1 is called receiver-proven.

---

## 8. CI design (D-003)

### 8.1 While the repo is public
GitHub Actions, GitHub-hosted standard runners (free and unlimited on public repos):

| Lane | Runner | Target | Runs |
|---|---|---|---|
| linux | `ubuntu-latest` (Ubuntu 26.04) | x86_64-unknown-linux-gnu | fmt, clippy, test, build --release, cargo-deny, npm check/test, CEF conformance + pixel tests under Xvfb |
| windows | `windows-latest` (Server 2025) | x86_64-pc-windows-msvc | clippy, test, build --release, npm; CEF tests once S4/R13 prove them |
| macos-arm64 | `macos-latest` (macOS 26, M1) | aarch64-apple-darwin | clippy, test, build --release, npm, renderer self-test; CEF conformance + pixel tests informational (D-027) |
| macos-x64 | `macos-15-intel` (available until August 2027) | x86_64-apple-darwin | clippy, test, build --release, renderer self-test (cold-start launch, then the 10 s Hello check; ADR 0078); CEF conformance + pixel tests informational |

- **Required vs informational (D-027, ADR 0076).** Every step of every lane gates the job except
  the conformance step on an informational lane (windows until S4/R13, macos-x64, macos-arm64).
  That step is a separate, named "informational" step: it still runs every case and prints every
  result, its real outcome is annotated on the run and in the job summary, and it never fails the
  job. Only the conformance step is informational; a build, fmt, clippy, unit-test or self-test
  failure fails the lane. Conformance is required on linux (K2g cases `pending (D-019)`, D-025).
- **macOS gate (D-027).** The 3-vCPU macos-arm64 runner starves CEF (false recoveries far from
  any page load), so the macOS recovery gate is the M2-mini reference instead: before each merge
  that touches renderer, host or recovery code, an S7a run on the M2 mini in an Aqua session, from
  the double-click kit, with the results committed in the PR (`docs/spikes/results/`). No larger
  runner.

- Triggers: `pull_request` (drafts too; never `pull_request_target`), `push` to `main`, nightly `schedule`, and
  `workflow_dispatch` for a branch that has no PR yet (ADR 0176; branch pushes no longer start a run of their own).
  `permissions: contents: read`. No secrets in the public phase. Third-party actions pinned by commit SHA (checkout,
  rust-cache, cache, setup-node).
- Caches: `Swatinem/rust-cache` per lane; `actions/cache` for the CEF minimal distribution keyed on
  `cef-<os>-<arch>-156.7.0+156.0.31` (141–340 MB compressed per OS; four OS caches fit well inside the 10 GB free cache);
  `npm ci` cache. A cache miss runs `cargo xtask cef`.
- Linux lane installs `libudev-dev`, the WebKitGTK 4.1 dev packages Tauri v2 needs, and Xvfb.
- NDI loopback and other real-runtime tests print a skip reason in CI (the runtime can't be redistributed into a public repo
  or cache). They run locally on a machine with NDI before M2/M6 are called done.
- A `concurrency` group cancels superseded runs on the same branch. Nightly on `main`: the full CEF test set on every lane
  that supports it, plus `cargo deny check advisories`.
- Release workflow (M6-Mac for the macOS arm64 installer, M6 Windows/Linux for the rest, D-031): on tags `v*`, build
  installers per lane and attach them as workflow artifacts. Signing and
  notarization need secrets, so that step is added only with Caleb's approval and only once the repo is private (or with
  environment-protected secrets that `pull_request` runs can't reach).

### 8.2 When the repo goes private: schedule and cost (review 1 F8)
Rates (Robin, E4): Linux $0.006/min, Windows $0.010/min, macOS (arm64 or Intel) $0.062/min, per-job minutes rounded up.
Assumed job length 20 min per lane (rev 1's figure; cef-rs's own jobs run 3–12 min with a warm CEF cache). Per run: Linux
$0.12, Windows $0.20, each macOS lane $1.24. The Free plan's $12/month is the **whole account's** allowance, shared with every
other private repo, so the figures below are gross and nothing is assumed to be free.

**Chosen private schedule (hosted only, until Caleb approves the self-hosted Mac):**
- Triggers: `pull_request` (opened/synchronize) and `push` to `main` only. No `push` trigger on feature branches, so a PR
  update runs once, not twice. `concurrency: {group: ${{ github.workflow }}-${{ github.ref }}, cancel-in-progress: true}`.
  `paths-ignore` for docs-only changes (`docs/**`, `*.md`).
- PR runs: Linux + Windows only. Estimated 30 PR updates/month.
- `main` merges: all four lanes. Estimated 6 merges/month (one per milestone card group).
- Nightly: Linux only, full CEF test set, and only if `main` moved since the last nightly (a first job compares SHAs and
  exits). At most 30/month; with 6 merges usually ≤ 6.
- Milestone tags and release builds: run on demand, approval-gated (tags are Caleb's).
- Caches: rust-cache + CEF cache per lane as in §8.1; rust-cache saves on main only (ADR 0078: branch copies had filled the
  10 GB and evictions broke CEF restores) (about 1 GB total of the 10 GB free per repo; 7-day idle eviction means a
  cold macOS cache after a quiet week, about +10 min on that run). Artifacts: test reports and dumps with `retention-days: 3`;
  installers only on tags. Artifact storage pricing is not in Robin's report; a question for her before the switch (§9).

| Item | Runs/month | Cost |
|---|---:|---:|
| PR: Linux + Windows | 30 | $9.60 |
| `main` merge: Linux + Windows | 6 | $1.92 |
| `main` merge: macOS arm64 + macOS x86_64 | 6 | $14.88 |
| Nightly Linux (worst case, `main` moved every day) | 30 | $3.60 |
| **Total, expected (nightly at its worst case)** | | **$30.00/month** |
| Sensitivity: 60 PR updates and 12 merges | | $56.40/month |

**What replaces macOS on PRs.** PRs that touch `crates/noplayout-{renderer,output,frames,pixels,ndi}`, `web/host` or the
xtask bundling must carry a `cargo xtask preflight` file from a native Apple Silicon Mac at the PR head (CEF conformance,
pixel goldens, dev-bundle launch) linked in the PR description; the reviewer checks the commit hash in it. Native Intel
macOS coverage is the hosted `macos-15-intel` lane on every `main` merge until GitHub retires it (August 2027); Rosetta smoke
is not counted as native Intel coverage (§8.3). The Mac Studio stays excluded from all timing acceptance (§5.7).

**Optional, Caleb-approved:** a self-hosted runner on the Mac Studio (dedicated macOS user with no org credentials, ephemeral
work dirs, local CEF cache; vegapunk sets it up) would run macOS arm64 on every PR at no compute cost and drop the
expected bill to about $22.56/month (the Intel lane stays hosted). GitHub advises against self-hosted runners on public
repos, so this happens only after the switch.

- The repo must have its Apache-2.0 licence (D-010) and a clean history audit (no NDI SDK, no facility data, no secrets) before the switch.
- A GitHub spending limit for Actions (account billing setting, Caleb's to set) caps surprises; suggested $60/month.

### 8.3 Intel macOS sunset (D-010, E-028)
Built and tested on `macos-15-intel` until GitHub retires it (August 2027), then build-only: cross-compiled on Apple Silicon,
smoke-tested under Rosetta, labelled "community-tested" in the README.

---

## 9. Cross-team notes (for Rayleigh to route)
- **Usopp (UI):** (1) the Shaped/Unshaped Advanced control has a per-mode default and hint (D-010). Fill + Alpha defaults to
  *Unshaped* (NDI's straight-alpha rule), hint "Choose Shaped only if your receiver is set to premultiplied (edges look bright
  or haloed)". Separate Fill & Key defaults to *Shaped*, IDEA's hint "Choose Unshaped if edges look dark on your switcher".
  The wizard mockup marks it TBD; these are the values to draw. (2) Ctrl+Space: the Test box can detect a grabbed key on every
  OS; the predictive warning line is possible on macOS (symbolic-hotkeys preference) and Linux (IBus/fcitx running) but not
  Windows. (3) API route names are fixed in §2.9.2 (`/api/v1/takeid/{n}/cue|take|next-step|out`) for Settings → Remote
  control. (4) Take & advance exists in the API and RossTalk; it has no default hotkey (D-007). (5) D-009 needs one new state
  in the data-source screens: a show's source that has no connection on this computer ("Not set up on this computer", with the
  Add dialog prefilled), plus the RossTalk on/off switch and port under Remote control → Advanced (D-010).
- **vegapunk:** nothing until the private-repo switch (§8.2 optional self-hosted runner, Caleb-approved) and any lab NDI
  machines.
- **Usopp (rev 2 additions, for a small UI addendum after Caleb approves this plan):** (6) new operator-facing states that
  need wording and placement: standby state per channel (ready / rebuilding / diverged / off); recovery flags on the On-air
  strip ("elapsed time not restored", "custom actions froze this graphic and it was skipped"); "Preview restarting…" after a
  promotion; journal-length warning ("restoring this graphic after a crash would take about N s"); per-page lag for web
  outputs in Health; settings apply failures that name the failed step (§2.11). The strings in this plan are placeholders.
  (7) Settings writes can now return "changed elsewhere, reload" (`409`).
- **Usopp (rev 3 additions, same addendum):** (8) the standby indicator's three states (*exact* / *ready, not exact for
  ⟨graphic⟩ up to ⟨L⟩* / *rebuilding, not ready*) and its remedy hint ("re-take ⟨graphic⟩ in a break"), §2.13.3a; (9) the
  per-instance time-shortfall flag with its bound `L`, on the On-air strip after a promotion or cold restore, and on a web
  output's row in Outputs for a late-joined page; (10) "Settings not fully applied" (degraded) and the two post-commit
  warnings, §2.11; (11) "NDI output restarted: a sender stopped responding", §5.4; (12) "Renderer can't draw" after the
  loop guard, §2.13.1. Engineering adds no screen for any of these; the placement is his.
- **Usopp (rev 4 additions, same addendum):** (13) flags are now **per timer**, so (8) and (9) name the timer, not only the
  graphic: a clock with its bound ("Scorebug clock up to 8 min 2 s behind") and any other timer without one ("Scorebug
  timed message may differ", "Ticker item may differ"), possibly two flags on one graphic; the quoted strings are
  engineering placeholders for his wording; (14) Health's amber "checkpoint discarded" note for a Designed graphic,
  §2.13.4.
- **Usopp (D-031 order, 2026-11-30):** (15) M4 and M5 ship before web outputs (M3) and data sources (M4.5), and first air
  runs without either. The built screens for M4/M5 leave out the Web output controls, the frame-lock note, web rows in
  Outputs and Health, and the data-source screens, DATA lights and linked-field states (no fake features); they arrive
  with M3 and M4.5. If he wants a visible placeholder in their place (or none), that is his call and his wording. The
  standby indicator and On-air flags of (8), (9) and (13) matter more at first air, because the scorebug's own clock
  (run from the operator screen or the API) is the common case until M4.5 (§2.13.3a "Game clocks at first air").
- **Robin:** no new research needed for M0–M4 or M4.5 (rev 4's "M0–M4.5", unchanged by the D-031 order). D-031 moves M5
  before first air; none is identified for it (its font `fsType` check and `ograf-server` smoke are specified here), and
  if one appears it goes to her before M5's cards start. Before the first public release: re-diff the NDI 6.4 EULA
  against 6.3.2 (her noted gap). Before the private switch: GitHub Actions artifact-storage quota and price for a private
  repo on the Free plan (§8.2).
- **Rayleigh:** `main` (4363981) carries D-001…D-014; it was merged into `design/plan` at 96a24c2 (merge, not rebase, so the
  reviewed 87908b9 stays reachable). Nothing pushed. A second cold review is gated on this revision.

---

## Open questions for Caleb

**Q1–Q5 are decided (D-015, 2026-11-26, "as recommended").** They stay here, rewritten to their real scope after review 2,
so the record shows what was approved and with which numbers. Only **Q6** is open. Numbers marked *est.* are estimates
until the M1/M2 spikes measure them.

**Q1. Recovery time. Decided: (a).**
- *Guaranteed:* a single failure of the active renderer (crash, hang, killed process, GPU stall) while the standby is
  **Exact** (§2.13.3a) brings the same picture back, running clocks included, in *est.* 0.15 s for a crash and *est.* 0.65 s
  for a hang; fail lines 0.5 s and 1 s, IDEA's limit 2 s. The output process survives a renderer failure, so the last
  good frame holds meanwhile and output never goes black. The standby is Exact for the first failure of a session, and
  again after any rebuild once no graphic on air has an exposed timer (data-fed, declared time-free, checkpointed, or
  taken after the rebuild; §2.13.3a rev 4).
- *Best effort, measured:* when no standby is promotable (a second failure inside the *est.* 0.6–2.5 s rebuild window, a
  graphic bug that freezes both copies), the channel rebuilds from scratch in *est.* 0.6–2.5 s with the Basketball show;
  the output process holds the last frame meanwhile. **An engine restart (K7) is different** (rev 4, review 3 Q1 wording):
  the output and renderer processes outlive the engine only for their 3 s orphan grace (§4.2) while the engine's restart
  budget is 5 s (R17), so the last frame holds for at most those 3 s, after which the NDI source disappears until the
  restarted engine brings it back.
- *Cost of the spare:* one more browser per channel, *est.* 150–400 MB RAM and 15–30 % more CPU per channel (R20).
- *Not chosen:* (b) a third pre-started browser to cover double failures (more RAM; still can't cover a freeze-both-copies
  bug); (c) no spare (≈ 1–3 s recoveries that also lose self-run clocks on the first failure).

**Q2. A third-party graphic's own running clock. Decided: (a) accept, flag, try S9.** Real scope, per review 2 N1:
- OGraf gives a host no way to read or set a graphic's internal timer. noPlayout restores it only in a copy that ran the
  graphic live. So a third-party clock the graphic runs itself (Basketball `startClock`, or `clockRunning: true` in its
  data) is exact on the **first** failover only. This is **not** limited to a short double-failure window: after that
  failover the replacement standby is rebuilt by replay, and from then on the next failure brings the clock back short by
  the clock's age at rebuild time (its *replay age*). The same happens in a web output opened, or reconnecting, mid-show.
- *Numbers:* a self-running game clock started at the tip, first renderer failure at 8:00 → exact; replacement rebuilt at
  ≈ 8:02; any second failure later in that half → the clock on air shows ≈ 8 min 2 s too much time remaining. A web output
  opened 15 min into the half shows its scorebug clock 15 min off for as long as that graphic stays on. Scores, steps and
  data are exact on every path; only time the graphic keeps by itself is affected.
- *What the operator sees:* before any failure, the standby indicator turns amber ("not exact for Scorebug clock, up to
  8 min 2 s") and suggests re-taking the graphic in a break, which makes the standby exact again; after a failure, the
  On-air strip flags the instance with the bound. Nothing is lost silently.
- *Always exact:* clocks fed from data (OES → `gameClock`, `clockRunning: false`) and every graphic built in noPlayout's
  editor (declared checkpoints and a time model based on server timestamps, §2.13.4). That is the recommended way to run
  live clocks; for the Basketball package, feeding the clock from OES avoids the issue entirely. OES arrives with M4.5,
  after first air (D-031); until then §2.13.3a "Game clocks at first air" says what is exact. Data-fed applies to the
  clock only: the same scorebug's timed message (`showMessage` with `autoHideSeconds > 0`) and the ticker's dwell are other
  timers in the graphic. A rebuilt copy may show an expired message again for its duration, or a different ticker item;
  each is flagged by name ("Scorebug timed message may differ"), never as a clock shortfall, and the data-fed clock stays
  reported exact (rev 4, review 3 N7, §2.13.3a). Using `autoHideSeconds: 0` with an explicit `hideMessage` avoids it.
- *Not chosen:* (b) require live-clock graphics to be data-driven or checkpointed (would refuse otherwise valid OGraf
  graphics). S9 may later remove most of the limitation; nothing depends on it.

**Q3. Free-run-only OS and the "drop no frames" soak. Decided: (b).** In free-run mode at 59.94 the browser draws at 60 Hz
and one drawn frame in every 1,000 is never shown (about once every 16.7 s); every output frame is present with correct
timecode. An OS that only passes in free-run mode has its 59.94/29.97 formats marked *partial* for the zero-drop soak claim
(still usable) until CEF #4311 is fixed, decided per OS after S1b (M2).

**Q4. 50 Hz and UHD on every OS. Decided: (a).** All eight formats stay required; the GPU shared-texture path is built in
v1 if S2 or the M6 runs show it is needed (ADR first). Franky returns with numbers before proposing any deferral.
*D-055 (2026-12-07), macOS arm64:* 2160p25 A is supported on M2-class (8 GB) hardware; 2160p29.97/50/59.94 A need bigger
hardware (§6.1 R3). No format leaves the list.

**Q5. Private CI. Decided.** The §8.2 reduced schedule (≈ $30/month expected, up to ≈ $56 at twice the activity; Intel
macOS checks after merge; native arm64 `preflight` on PRs) and a $60/month Actions spending limit set at the private switch.

**Q6. Reference hardware for timing tests. Open.** IDEA names an M-series Mac mini and a mid-range Windows PC with a discrete
GPU for the soak. Timing and recovery tests also need a named Linux box, and native Intel-Mac timing needs a real Intel Mac
(the CI runner is a VM). **Recommend:** name the Linux box now (any desktop with a discrete GPU), and accept CI-runner-only
coverage for Intel Macs (functional, not timing) given the 2027 sunset. Needed before M1's S7a/S1a runs on Linux.

## Review 3 disposition

Scoped cold review 3 (`~/OrgWork/projects/noplayout/reviews/plan-review-3.md`, verdict REWORK) is accepted in full;
nothing is rebutted. N2, N3, N4 and N6 were closed there, D-015's scope accepted; rev 4 changes only the items below. Each
row answers that finding's "Required correction" (or "Correction") clause by clause.

| Finding | Required correction (review's words, condensed) | Change | Section |
|---|---|---|---|
| N7 [blocking] scorebug declaration misses its auto-hide timer and can falsely certify Exact | include every self-timed scorebug entry point (conservatively `showMessage` is enough) | Single-trigger `selfTimedAfter` withdrawn. Declarations list **every timer** with its entry points (`time.timers[]`, E-058); scorebug sidecar declares `clock` (`startClock`, `clockRunning`) and `message` (`showMessage` with `autoHideSeconds > 0`; a missing/non-numeric value counts as arming, so the condition can only narrow) | §2.13.3a, E-058, E-052 (amended) |
|  | distinguish an exact data-fed clock from a different inexact timer in that instance's flag | Exposure and flags are **per timer**: `clock` kind carries the `L` bound, `timer` kind reads "may differ"; standby indicator, On-air strip and web rows name the timer ("Scorebug timed message may differ"); a data-fed clock is never flagged because the message timer is exposed | §2.13.3a, Q2, §9 Usopp (13) |
|  | add expired-message replay and immediate post-rebuild promotion / late-join cases | §2.13.6 kill → rebuild cases 6 (expired message, second K1 ≤ 100 ms after `Synced`; standby must never claim Exact, clock must stay unflagged), 7 (`autoHideSeconds: 0` control, Exact) and 8 (late join ≤ 100 ms after `Synced`, both variants); run in M1 S7a | §2.13.6, §7 M1 task 8 |
|  | keep the graphic unmodified | Unchanged: declarations live in `noplayout.recovery.json`; the package stays at D-012's sha256 | §2.13.3a |
|  | reconcile the recovery-probe variants | Two fixtures: `probe-static` (no timer, really time-free) declared `time: none` → Exact; `probe-timed` undeclared → Ready, inexact; `probe-timed` with a **false** `time: none` sidecar is a **negative control** asserting the visible error, never counted as an Exact success | §2.13.6, R24 |
|  | (task scope) audit the other five Basketball graphics | Source audit table: ticker `dwell` timer (armed only while visible, so `playAction`); matchup, stat card, lower third, sponsor bug `time: none` (finite animations only); base-library and preview-page matches explained. Kept honest by a **CI declaration audit** (`noplayout.recovery.audit.json`, fails on any unlisted timer pattern or stale entry) | §2.13.3a, §7 M1 task 8, R24 |
| N8 [should] no-checkpoint path and two omitted edge tests | define an initial checkpoint after load, or exact timestamped full replay until the first checkpoint | **Load frontier** (E-059): until the first valid checkpoint, restore = `load` at its original `loadTs` + the whole journal with original `ts`, `replay: true`; whole journal kept for checkpoint-declaring instances; `Snapshot` layers carry `loadTs` | §2.13.2, §2.13.3, §2.13.4 step 4, §4.3 |
|  | state the fidelity/flag outcome, including invalid-checkpoint fallback for Designed graphics | New fidelity `replayed-timed` (counts as exact, no flag); outcome table for valid / none yet / all invalid; an invalid checkpoint is discarded with `checkpoint_discarded` in Health, the instance is re-loaded in that page and restored from an older checkpoint or the load frontier. Rev 3's "fallback to flagged `replayed`" withdrawn, which removes the label contradiction | §2.13.3a, §2.13.4 steps 2 and 4, E-056 (amended) |
|  | deterministic tests: (a) death/rebuild and web join before the first checkpoint; (b) overlapping pair resolving out of order during a checkpoint request, asserting the cut and exactly-once tail | Load-frontier edge tests 1–3: (1) K1, standby rebuild, cold path, web join and K7 before any checkpoint, all exact and unflagged; (2) forged / failing checkpoints fall back exactly; (3) `checkpoint-probe` latch test, A/B held, B resolves first → `CheckpointDeferred`, cut only after A, `frontierSeq = n + 1`, A/B/C applied exactly once (plus a variant). The cut rule now states that it waits for **no** unresolved action of `i` | §2.13.4 step 1, §2.13.6, §7 M5 task 2 |
| N9 [minor] frozen-time model double-counts nine step violations | count a violating transition once, or report the two diagnostics separately; update the table; keep the ideal controls and both failing mutations; widen no tolerance | `oracle_model.py` counts the step predicate once per transition, uses the median `P̂_src` as §5.5 specifies, and reports `Δs ≤ 0` as a separate column. Re-run: freeze mutation **10** step errors (9 of them Δs ≤ 0), band 165.8 ms, still fails; repeat mutation still fails; every ideal control unchanged; no threshold changed. Matches the review's independent count | §5.5; `~/OrgWork/projects/noplayout/design/oracle_model.py`, `oracle_out.rev4.txt` |
| Q1 wording (exit criterion, not a finding) | scope the "last frame holds" statement to a surviving output process / its 3 s grace | Q1 now says the last frame holds through renderer failures (the output process survives), and that on an engine restart (K7) it holds only for the 3 s orphan grace against a 5 s restart budget, after which the NDI source disappears until the engine is back. The decision itself is unchanged | Q1 |

## Review 2 disposition

Cold review 2 (`~/OrgWork/projects/noplayout/reviews/plan-review-2.md`, verdict REWORK, converging) is accepted in full;
nothing is rebutted. F3, F6, F8, F9, F10 and F11 were resolved there; the partly-resolved findings are closed through N1–N6.

| Finding | Change | Section |
|---|---|---|
| N1 [blocking] standby "alive/Synced" is not same-state after a rebuild; Q1/Q2 understated the scope | Per-page, per-instance **fidelity** (`live` / `checkpointed` / `replayed`) recorded by the engine; **time exposure** from manifest or sidecar declarations, worst case for undeclared graphics; shortfall bound `L = t_rebuild − t_expose`, fixed at rebuild, growing with replay age; three **standby eligibility** states (Exact / Ready, inexact / Not ready) shown before any failure; exactly when the same-state guarantee holds, how exactness comes back (re-take, checkpoint) and what happens when it can't (promote anyway, flag with `L`); web late join/reconnect under the same rules; divergence never used as proof of equality. Tests: kill → rebuild → wait → second kill (five cases), web late-join clock test, sidecar on/off. Q1/Q2 rewritten with the real scope and numbers, as decided by Caleb (D-015) | §1, §2.1, §2.13.1, §2.13.3, §2.13.3a, §2.13.5, §2.13.6, §4.3, §7 M1/M3/M5/M6, §9, Q1, Q2, E-041, E-045, E-052 |
| N2 [should] mode-B oracle time base in the wrong domain | `m` withdrawn; fixture draws its rAF timestamp `s` (source domain); decoder checks the source period, a per-step check and a lag band; thresholds table updated. Exact-arithmetic model: ideal 60 → 59.94 gives 10 skips, 0 step errors, band 16.67 ms (bound 20.8), where rev 2's rule gave 20 failures; frozen-time-base and repeated-paint mutations fail | §5.5, §7 M1, E-048, E-053; `~/OrgWork/projects/noplayout/design/oracle_model.py` |
| N3 [should] persistence failure after resources were applied | Commit point = the `settings.json` rename; pending carries the candidate's hash; old resources held until commit; a failure table with outcome, running resources, API view, files and next-start result for every step incl. post-commit warnings and a failed rollback (**degraded** state); startup tells a committed leftover from an interrupted apply by hash; M4 injects every row | §2.9.2, §2.11, §7 M4, E-050, E-054 |
| N4 [should] stuck SDK sender has no executable ownership/termination path | Slow (≤ 2 s) vs stuck (≥ 2 s); a stuck submit **recycles the output process** (the K6 path), the only termination the OS guarantees, with its cost stated (both planes drop; *est.* 1–3 s receiver reconnect on top of the ≥ 2 s; new timecode epoch) and a loop guard; quarantine thread considered and rejected (S7b tries it once, informational) | §2.4a, §2.13.1 K5, §5.4, §7 M1/M2, E-049, E-055 |
| N5 [should] checkpoint cut and tail not defined | Quiescent per-instance cut with `frontierSeq` and `cutTs`, synchronous state capture, never delays an on-air action; restore = load → restore → tail with original `ts`; the **Designed time model** (time state derived from `ts` and `serverNow()`) makes the tail time-faithful by construction; property test and second-kill test in M5 | §2.5, §2.13.4, §4.3, §7 M5, E-045, E-056 |
| N6 [should] PaintStall can't tell a static scene from a GPU stall | Forced-repaint **paint probe** (`BrowserHost::invalidate` after 100 ms without a paint, answered within 250 ms by any healthy scene), judged by the output process; rAF demoted to diagnostics; loop guard for repeat stalls; static-scene control test and stall injection with rAF advancing and stopped; S7a checks `invalidate` under external begin-frame per OS | §2.4, §2.5, §2.13.1 K2g, §2.13.6, §7 M1, E-043, E-057 |
| M1 note: injection 8 needs a sender before M2 | M1 builds the `FrameSink` trait, per-plane sender threads, queues and progress monitor with `DumpSink`; injection 8 blocks a `DumpSink` thread; `NdiSink` joins the same threads in M2, where the injections run again at a receiver | §2.4a, §5.5, §7 M1/M2 |

## Review 1 disposition

All eleven findings are accepted; none is rebutted. "Section" is where the change lives.

| Finding | Change | Section |
|---|---|---|
| F1 [blocking] 2 s recovery: no origin, kinds or budget | Output process owns the clock and NDI, so output holds through renderer failures; warm standby renderer per channel; failure kinds K1–K7 (nine rows) with detectors and budgets; t0/t1 defined at an independent NDI receiver; per-stage budget table; early S7a (M1) gate with the Basketball on-air set, S7b (M2) at a receiver; heartbeat tightened to 100 ms / 500 ms, inside IDEA's bounds | §2.1, §2.4, §2.4a, §2.13.1, §2.13.5, §4.2, §7 M1/M2/M6, E-040, E-041, E-043, Q1 |
| F2 [blocking] capped replay loses state | Cap and `goto` fallback withdrawn; uncapped persisted journal of every dispatched action, no compaction for third-party graphics; warm standby holds live state incl. internal clocks; explicit guarantee table by state class; operator flags for what cannot be rebuilt; declared checkpoint for Designed graphics; `addPoints` ×257 and `startClock` tests on warm and cold paths | §2.7, §2.13.2–§2.13.4, §2.13.6, §7 M1/M3/M4/M5, E-019 (superseded), E-044, E-045, Q2 |
| F3 [should] M5 implicit | M5 builds to UI rev 3 §3.1–§3.5 control by control and to IDEA §5.2; seven acceptance fixtures (shapes, text, images, clock, all field kinds, animation, lower third) plus editor behaviour tests | §7 M5 |
| F4 [blocking] counted defects pass | Pixel-only receiver-side oracle (counter + time-base + alpha-only patches); numeric thresholds per mode and rate; eight injected faults that must fail; mode B's 1000:1001 conversion stated as conversion, never as zero-drop; soak bar = mode A row | §5.2, §5.5, §6 R1, §7 M2/M6, E-006, E-048, Q3 |
| F5 [should] settings apply not transactional | Single owner with effective revision and `If-Match`; validate → plan → pending → apply with undo → commit; last-good = last applied; migration, future-version and interrupted-apply rules; full fault matrix | §2.9.2, §2.11, §7 M4, E-020, E-050 |
| F6 [should] ordering/authority across incarnations | Instance generation; renderer incarnation + launch token; loopback + token authority binding; promotion barrier; per-instance result commit in `seq` order; atomic snapshot-to-live handoff; tests | §2.5, §2.7, §2.14, §4.3, E-046 |
| F7 [should] paint identity and sender backpressure | Paint identity `(inc, paint_seq)` separate from slot `k`; no begin-frame inference; ring states with CAS, reader never overwritten; per-sender threads, one-deep queues, `pair_partial`; progress monitor and K5 | §2.4, §5.3, §5.4, E-042, E-049 |
| F8 [should] private CI cost | Real schedule (PR Linux/Windows, merges all four, Linux nightly only when `main` moved), dedup/cancel, cache and artifact policy; $30.00 expected, $56.40 sensitivity; native-Mac `preflight` replaces macOS on PRs; hosted Intel lane on merges; Rosetta not counted | §8.2, Q5 |
| F9 [should] fallbacks hide gaps | Fallback status table (in scope / partial / stop / Caleb deferral) with evidence owners; R1/R2/R3/R7/R13 rewritten; platform × format × test coverage table; passed vs skipped vs unexercised reporting | §6, §6.1, §6.2, §7 M6, Q4 |
| F10 [should] S1 ↔ M2 circular | S1a in M1 at paint level (provisional, no NDI needed) and S1b in M2 at a receiver (final); M1 order stated | §5.6, §7 M1/M2, spikes table |
| F11 [blocking] no server timestamp | `ts` with UTC (non-decreasing within a run), engine monotonic and channel slot domain on every action and journal entry; `TimeSync` and per-page lag; stated as informational, not scheduling; tests | §4.3, §2.14, §7 M3, E-047 |
| Gap: web-output test pattern | Test pattern drives every web role; M3 tests it | §2.10.2, §7 M3 |
| Gap: later JSON/HTTP/CSV/Sheets sources | Extension point kept explicit (already in rev 1's §2.8 revision) | §2.8 |
| R11/R12 superseded | Reconciled with D-013/D-014; Basketball committed in M0; OES corpus ported | §6, §7 M0/M4.5 |
| API audit notes (`FrameRate::new`/`connection_count` return `Result`; no borrowed builder into owned submit; backpressure) | Written into the NDI section | §2.10.1 |

## Process note
- Tier: rev 4 written by Franky on the frontier model (card t_e861eb8b), no subagents. Inputs: scoped cold review 3
  (`~/OrgWork/projects/noplayout/reviews/plan-review-3.md`, Codex gpt-6.1-sol), rev 3 (d743711). Scope held to N7, N8,
  N9 and the Q1 wording the review's exit line names; no other section was reopened.
- Verified myself for rev 4 on 2026-11-26, in the unmodified package sources: the scorebug's `showMessage` arms
  `setTimer(… hideMessage …, autoHideSeconds * 1000)` only when `autoHideSeconds > 0` (manifest: number, 0–600, default 0);
  the scorebug's 50 ms `setRepeat` tick is armed at the initial `load` and only counts while `running`; the ticker's
  `_schedule` returns early unless visible, unpaused and with ≥ 2 items, and `nextItem`/`previousItem` while hidden only
  move the index; the matchup, stat card, lower third and sponsor bug use only fixed-duration `anim`/`stagger`/`countUp`
  calls; `lib/ograf-base.mjs`'s only other timer is `whenImagesReady`'s 3 s bound. The N9 re-count: `oracle_model.py` run
  after the fix (output `oracle_out.rev4.txt`; rev 3's model kept as `oracle_model.rev3.py`).
- Not verified, stated as such: I did not re-run the reviewer's Chromium reproduction of the expired message; N7 is
  accepted on the review's executed evidence and my reading of the same code. The declaration audit scan is designed here,
  not built; its pattern list is a tripwire, and the recovery tests remain the proof.
- Not done: no code; no build cards (Rayleigh creates them after Caleb approves); nothing pushed. This is the last design
  round: Rayleigh checks N7–N9 against review 3's "Required correction" text, then takes the plan to Caleb.

Rev 3 process note (t_184845fe), kept for the record:
- Tier: rev 3 written by Franky on the frontier model (card t_184845fe), no subagents. Inputs: cold review 2
  (`~/OrgWork/projects/noplayout/reviews/plan-review-2.md`, Codex gpt-6.1-sol), Caleb's D-015 (relayed by Rayleigh on the
  card, mid-run, and merged from `main` at 4e4e538 before this commit), rev 2 (c90763d).
- Caleb's answer arrived before this revision was finished and is binding: Q1–Q5 as recommended, Q2 explicitly including
  N1's scope. Rev 3 therefore states the limitation as an owner-approved one, with numbers, instead of asking.
- Verified myself for rev 3 on 2026-11-26: the Basketball package sources (only `bball-scorebug` and `bball-ticker` call
  `setTimer`/`setRepeat`; the scorebug's clock runs from `performance.now()` deltas and starts via `startClock` or
  `clockRunning: true`; the ticker flips on a `dwellSeconds` timer); `ImplBrowserHost::{invalidate, was_resized}` present in
  the cef 156.7.0 bindings for every target we build (x86_64/aarch64 macOS, x86_64 Windows, x86_64 Linux); grafton-ndi
  3.0.0 `Sender::submit_video` exists as named; the review's N2 arithmetic, reproduced with an exact-rational model
  (`~/OrgWork/projects/noplayout/design/oracle_model.py`, output `oracle_out.txt` alongside) that also checks the
  replacement thresholds and two mutations.
- Not verified, stated as such: whether `invalidate` yields a paint under `external_begin_frame_enabled` (S7a), receiver
  reconnect time after an output recycle (S7b), and the NDI SDK's behaviour with a second same-name sender while one is
  wedged (informational in S7b). Every *est.* number is still an estimate.
- Not done: no code; no build cards (Rayleigh creates them after Caleb approves); nothing pushed. A third cold review,
  scoped to review 2's findings, is the next gate.

Rev 2 process note (t_63bf63cf), kept for the record:
- Tier: rev 2 written by Franky on the frontier model (card t_63bf63cf), no subagents. Inputs: cold review 1
  (`~/OrgWork/projects/noplayout/reviews/plan-review-1.md`, Codex gpt-6.1-sol), `docs/01-decisions.md` D-001…D-014 (merged
  from `main` at 96a24c2), IDEA.md, UI.md rev 3, Robin's foundations report and addendum.
- Verified myself for rev 2 on 2026-11-26: iceoryx2 0.10.1 and memmap2 0.9.12 version, date, licence and MSRV from crates.io
  (API not yet read in source: M1 task 4 / S8); the OGraf v1 graphics manifest schema at 945f8bb allows `^v_.*` vendor keys
  (basis for `v_noplayout`); in the cef 156.7.0 sources: `execute_java_script`, `execute_dev_tools_method`,
  `add_dev_tools_message_observer`, `set_windowless_frame_rate`, `on_render_process_terminated`; in the Basketball package:
  `addPoints` (defaults `points = 2`), `startClock`/`stopClock`/`setClock`/`resetShotClock`, `showMessage`, the
  `gameClock`/`shotClock`/`clockRunning` data fields, the internal clock driven by `performance.now()`, and its size
  (4.6 MB, 111 files, 75 fonts/images); the eight IDEA formats; CI arithmetic recomputed from Robin's rates.
- Estimates, not measurements: every number marked *est.* and the §2.13.5 stage budget; standby CPU/RAM cost. S7a/S7b, S1a/S1b,
  S2 and S8 replace them with measurements before anything depends on them.
- Not done: no code compiled or run; no build cards (Rayleigh creates them after Caleb approves); nothing pushed; no GitHub
  repo. A second cold review is gated on this revision.

Rev 1 process note (t_95b8a2c9), kept for the record:
- Verified myself on 2026-11-26: every crate pin in §3 against the crates.io API (version, date, licence, MSRV); the cef,
  grafton-ndi, daktronics-allsport-5000 and interprocess APIs this plan names, read in the downloaded `.crate` sources at those
  exact versions; axum/tower-http/utoipa-axum/tokio-serial/jsonschema dependency ranges via the crates.io dependencies API;
  the OGraf HEAD commit (945f8bb), its nine examples and the Server API paths and RenderTarget shape in `server-api.yaml` at that
  commit; npm latest versions and the svelte-check TypeScript peer range; Rust stable 1.100.0; CEF #4311 still open; OES framing
  (STX/type/CR as `protocol.py` builds it; its "no checksum" was wrong, corrected by D-066, §2.8 and ADR 0181), nine
  sport parsers and 9600 baud in `unc-virtual-score-server` (MIT).
- Taken from Robin without re-checking: CEF behaviour quotes (#4166, #4357, premultiplied OSR output), the NDI alpha documentation
  and receiver behaviour, CI runner labels and pricing, the CasparCG/OBS code findings, RossTalk/XPression command semantics.
- New findings beyond Robin's report: `daktronics-allsport-5000` 0.5.0 has zero tests and skips the packet checksum;
  `jsonschema`'s default features enable HTTP schema resolution; `serialport` is MPL-2.0; TypeScript 7 is outside svelte-check's
  supported range. (Rev 1 also listed "OES has no checksum" here; **corrected by D-066**: OES frames carry a 7-bit
  checksum over STX..Outputs that clockBurn verified on real captures, so a bad checksum, not only length and field
  ranges, marks a decode error; §2.8, ADR 0181.)
- Not done: no code compiled or run. S1–S6 are the first measurements. No build cards were created (Rayleigh creates them after
  Caleb approves). Nothing pushed; no GitHub repo created.
