# Architecture Decision Records

Standard: GeneralDocuments/project-adr-template.md. Newest at the bottom.

ADRs 0001–0059 were backfilled in M0 from `DECISIONS.md` E-001…E-059 at 561e4a6 (E-035): ADR NNNN is entry E-NNN, its text copied verbatim. Product decisions (D-nnn) stay in `docs/01-decisions.md`. From M0 on, a design choice gets its ADR here in the same PR.

| ADR | Title | Status | Date |
|-----|-------|--------|------|
| [0001](0001-process-model.md) | Three process kinds: app, headless engine, one renderer per channel | accepted | 2026-11-26 |
| [0002](0002-workspace-layout.md) | Cargo workspace split; renderer does not link the engine core | accepted | 2026-11-26 |
| [0003](0003-ui-framework.md) | UI framework: Tauri v2 (stable) + system webview | accepted | 2026-11-26 |
| [0004](0004-ui-front-end.md) | UI front end: Svelte 5 + TypeScript | accepted | 2026-11-26 |
| [0005](0005-cef-paint-mode.md) | CEF paint mode: CPU `on_paint`, shared texture off in v1 | accepted | 2026-11-26 |
| [0006](0006-frame-pacing.md) | Frame pacing: integer per-channel clock; drive mode chosen per OS by S1 | accepted | 2026-11-26 |
| [0007](0007-ndi-crate.md) | NDI crate: grafton-ndi 3.0.0 behind our own trait | accepted | 2026-11-26 |
| [0008](0008-where-ndi-is-sent.md) | NDI sending happens inside the renderer process | superseded by 0040 | 2026-11-26 |
| [0009](0009-shaped-vs-unshaped-defaults.md) | Shaped vs unshaped defaults, per output mode | accepted | 2026-11-26 |
| [0010](0010-ndi-wire-details.md) | NDI wire format BGRA/BGRX, explicit timecode, SDK clocking off | accepted | 2026-11-26 |
| [0011](0011-ndi-runtime.md) | NDI runtime detected and linked, never bundled | accepted | 2026-11-26 |
| [0012](0012-ipc-transport-and-encoding.md) | IPC: local sockets + postcard; no shared memory in v1 | accepted; superseded in part by 0042 | 2026-11-26 |
| [0013](0013-monitor-frames.md) | Monitor frames: downscaled JPEG, credit flow control | accepted | 2026-11-26 |
| [0014](0014-one-cef-browser-process-per-channel.md) | One CEF browser process per channel | accepted | 2026-11-26 |
| [0015](0015-cue-preloads.md) | Cue preloads the graphic into a hidden slot | accepted | 2026-11-26 |
| [0016](0016-web-fill-and-key.md) | Web fill/key pages made from the same scene with SVG colour-matrix filters | accepted | 2026-11-26 |
| [0017](0017-one-host-runtime-program-authoritative.md) | One OGraf host runtime for every page; the CEF program page is authoritative | accepted | 2026-11-26 |
| [0018](0018-how-the-engine-drives-pages.md) | Pages are driven over a WebSocket host protocol, not CEF process messages | accepted | 2026-11-26 |
| [0019](0019-crash-recovery.md) | Crash recovery by replaying each instance's action log with `skipAnimation` | superseded by 0041, 0043, 0044, 0045 | 2026-11-26 |
| [0020](0020-settings-store.md) | Settings: JSON, atomic write, last-good, validation in Rust | accepted | 2026-11-26 |
| [0021](0021-take-ids.md) | Take IDs: u16, unique per show, enforced in the engine | accepted | 2026-11-26 |
| [0022](0022-decoder-plug-ins.md) | Decoder plug-ins: compiled in, one crate per decoder | accepted | 2026-11-26 |
| [0023](0023-real-captures-gate-decoders-oes-only-in-v1.md) | Decoders are gated on real captures; OES only in v1 | accepted | 2026-11-26 |
| [0024](0024-ograf-spec-vendoring-and-offline-validation.md) | OGraf spec vendored at a commit; manifest validation never uses the network | accepted | 2026-11-26 |
| [0025](0025-edit-mode-preview-through-cef.md) | Edit-mode preview rendered by a CEF renderer | accepted | 2026-11-26 |
| [0026](0026-ograf-server-api-mapping.md) | OGraf Server API mapping: renderer = channel, RenderTarget = `{layer}` | accepted | 2026-11-26 |
| [0027](0027-openapi-from-code.md) | OpenAPI generated from code with utoipa | accepted | 2026-11-26 |
| [0028](0028-intel-macos.md) | Intel macOS: tested until GitHub retires the runner, then build-only | accepted | 2026-11-26 |
| [0029](0029-toolchain.md) | Toolchain pinned to Rust 1.100.0, edition 2024 | accepted | 2026-11-26 |
| [0030](0030-jpeg-encoder.md) | Pure-Rust JPEG encoder | accepted | 2026-11-26 |
| [0031](0031-serialport-mpl-2-0.md) | Accept `serialport` (MPL-2.0) | accepted | 2026-11-26 |
| [0032](0032-licence-gate.md) | cargo-deny licence allowlist; nothing copyleft in the renderer | accepted | 2026-11-26 |
| [0033](0033-engine-death-and-restore.md) | Engine death: renderers and output processes exit; supervised restart restores, cold start asks | accepted | 2026-11-26 |
| [0034](0034-network-exposure.md) | Network exposure default as IDEA says (open on the LAN), token optional | accepted | 2026-11-26 |
| [0035](0035-adrs.md) | ADRs in `docs/adr/`, one per accepted entry | accepted | 2026-11-26 |
| [0036](0036-repo-licence.md) | Repo licence Apache-2.0 | accepted | 2026-11-26 |
| [0037](0037-rosstalk-compatible-listener.md) | RossTalk-compatible listener in v1, off by default | accepted | 2026-11-26 |
| [0038](0038-data-source-storage-and-loss-behaviour.md) | Data-source connections per computer, mappings per show; hold on loss | accepted | 2026-11-26 |
| [0039](0039-take-onto-an-occupied-layer.md) | TAKE onto an occupied layer replaces it with a cut | accepted | 2026-11-26 |
| [0040](0040-per-channel-output-process-owns-the-clock-and-ndi.md) | Per-channel output process owns the clock and the NDI senders | accepted | 2026-11-26 |
| [0041](0041-warm-standby-renderer-per-channel.md) | Warm standby renderer per channel, live-mirrored | accepted | 2026-11-26 |
| [0042](0042-shared-memory-paint-ring.md) | Shared-memory paint ring per renderer (iceoryx2 or own ring) | accepted; superseded in part by 0063 | 2026-11-26 |
| [0043](0043-failure-kinds-and-the-recovery-measurement.md) | Failure kinds, detectors and the recovery measurement | accepted | 2026-11-26 |
| [0044](0044-uncapped-on-air-journal.md) | Uncapped on-air journal; no compaction for third-party graphics | accepted | 2026-11-26 |
| [0045](0045-time-dependent-state.md) | Time-dependent state: declared checkpoints, flags, no silent loss | accepted | 2026-11-26 |
| [0046](0046-identities-authority-and-result-order.md) | Identities, authority binding and ordered result commit | accepted | 2026-11-26 |
| [0047](0047-server-timestamps.md) | Server timestamps on the host protocol | accepted | 2026-11-26 |
| [0048](0048-pacing-acceptance-by-a-receiver-side-oracle.md) | Pacing acceptance by a pixel-only receiver-side oracle | accepted | 2026-11-26 |
| [0049](0049-paint-identity-one-conversion-per-sender-threads.md) | Paint identity, single conversion, per-sender threads | accepted | 2026-11-26 |
| [0050](0050-settings-apply-transaction.md) | Settings apply transaction with one owner and an effective revision | accepted | 2026-11-26 |
| [0051](0051-fallback-completion-status.md) | Fallback completion status; required formats and platforms stay required | accepted | 2026-11-26 |
| [0052](0052-recovery-fidelity-per-replica-copy-and-standby-eligibility.md) | Recovery fidelity per replica copy; promotion eligibility; what the 2 s same-state guarantee covers | accepted | 2026-11-26 |
| [0053](0053-pacing-oracle-time-base-in-the-source-domain.md) | Pacing oracle time base in the source domain, plus a lag band | accepted | 2026-11-26 |
| [0054](0054-settings-commit-point-and-post-apply-failures.md) | Settings: one commit point, defined outcome for every persistence and rollback failure | accepted | 2026-11-26 |
| [0055](0055-a-non-returning-ndi-submit-recycles-the-output-process.md) | A non-returning NDI submit recycles the output process; slow submits keep the sender | accepted | 2026-11-26 |
| [0056](0056-declared-checkpoint-protocol-and-the-designed-time-model.md) | Declared checkpoint protocol: quiescent cut, frontier seq, timed tail inside restore | accepted | 2026-11-26 |
| [0057](0057-paintstall-detected-by-a-forced-repaint-probe.md) | PaintStall detected by a forced-repaint probe, not by rAF | accepted | 2026-11-26 |
| [0058](0058-time-declarations-list-every-timer.md) | Time declarations list every timer with its entry points; exposure and flags per timer; CI declaration audit | accepted | 2026-11-26 |
| [0059](0059-load-frontier-for-checkpoint-declaring-graphics.md) | Load frontier: exact timestamped full replay before the first checkpoint and as the last fallback (`replayed-timed`) | accepted | 2026-11-26 |
| [0060](0060-immutable-ograf-package-library.md) | Immutable OGraf package snapshots and offline import boundaries | proposed | 2026-11-27 |
| [0061](0061-provisional-drive-mode.md) | Provisional drive mode per OS (S1a): macOS A, Windows/Linux pending | draft | 2026-11-27 |
| [0062](0062-host-bus-commit-rules.md) | Host-bus commit rules: replay never commits, lost renderers resolve as 504, late pages get commands live | proposed (accepted when Caleb approves the PR) | 2026-11-27 |
| [0063](0063-own-paint-ring-transport.md) | Paint ring transport: own ring over libc `mmap` / `CreateFileMappingW`; iceoryx2 not evaluated (supersedes 0042 in part) | proposed (accepted when Caleb approves the PR) | 2026-11-27 |
| [0064](0064-pixel-golden-budgets.md) | Pixel goldens: per-OS shape goldens, premultiplied colour compare, fixed budgets (0 px shape, ≤ 32 px text) and a changed-score negative control | proposed (accepted when Caleb approves the PR) | 2026-11-27 |
| [0065](0065-recovery-fidelity-record.md) | Recovery fidelity record: engine-fed exposure, parent sidecar capture on single-graphic import, divergence rebuilt once then tolerated as inexact | proposed (accepted when Caleb approves the PR) | 2026-11-28 |
| [0066](0066-conformance-cases-and-renderer-recoveries.md) | Conformance cases and renderer recoveries: inconclusive, one re-run on a fresh engine, two in a row fail (D-024) | proposed (accepted when Caleb approves the PR) | 2026-11-28 |
| [0067](0067-k3b-k4-k5-k6-recovery.md) | K3b by the unanswered live action + quarantine, ruled at the end of the 1 s window (amended, D-030), K4 UI-thread probe on the ipc thread (proto 3), K5/K6 output recycle on the old slot phase with one loop guard | proposed (accepted when Caleb approves the PR) | 2026-11-28 |
| [0068](0068-s7a-harness-and-recovery-judging.md) | S7a harness and recovery judging: 500 ms standby apply grace (`settled_seq`), K2g stall from the oldest unanswered probe, receiver crops vs a reference engine | proposed (accepted when Caleb approves the PR) | 2026-11-28 |
| [0069](0069-ci-linux-k2g-pending-and-poison-action-sequences.md) | CI linux K2g cases `pending (D-019)` (D-025); poison action accepted as `[K3b/cold]` or `[K2g\|K3a/warm, K3b/cold]` on the promoted copy | proposed (accepted when Caleb approves the PR) | 2026-11-28 |
| [0070](0070-case-6-7-loop-guard-case-8-m3-one-engine-at-a-time.md) | Cases 6/7 second kill: cold inside the loop guard, warm past it; case 8 picture check to M3; one engine at a time in the conformance harness (D-025); the dump writes off the sender thread; a recovered reference is replaced | proposed (accepted when Caleb approves the PR) | 2026-11-28 |
| [0071](0071-macos-time-constraint-policy-pacer.md) | macOS: the pacer and begin-frame threads under `THREAD_TIME_CONSTRAINT_POLICY` | rejected (tried and reverted in PR #2) | 2026-11-28 |
| [0072](0072-k2g-page-load-grace.md) | K2g page-load grace (D-026): ignore a `PaintStall` within 1.5 s of any `PageLoaded` | proposed (accepted when Caleb approves the PR) | 2026-11-29 |
| [0073](0073-windows-engine-output-priority-class.md) | Windows: the engine and the output run in the above-normal priority class | proposed (accepted when Caleb approves the PR) | 2026-11-29 |
| [0074](0074-s7a-clock-origin-from-engine-issue.md) | S7a clock checks judge a paint by its own time; actions are timed from the engine's issue | proposed (accepted when Caleb approves the PR) | 2026-11-29 |
| [0075](0075-renderer-start-up-bound.md) | Renderer start-up bound (D-028): until the first `PageLoaded`, K4 UI latency and K3a first beat are replaced by 5 s from configure | proposed (accepted when Caleb approves the PR) | 2026-11-29 |
| [0076](0076-ci-informational-conformance-step.md) | CI: macos-arm64 conformance informational (D-027) as a separate step whose real result is annotated; never `continue-on-error` on the job | proposed (accepted when Caleb approves the PR) | 2026-11-29 |
| [0077](0077-k2g-pending-when-the-stall-never-bites.md) | K2g cases report `pending` when the GPU-process stall provably did not stop paints (macos-x64 CI); a bitten, undetected stall still fails | proposed (accepted when Caleb approves the PR); decision confirmed (D-029) | 2026-11-29 |
| [0078](0078-ci-self-test-cold-start-and-cef-cache-miss.md) | CI self-test: a bounded cold-start launch before the 10 s Hello check; a CEF cache miss exports into an empty directory | proposed | 2026-11-29 |
| [0079](0079-warm-standby-eligible-mid-action.md) | Warm standby stays eligible during a long, progressing action: the beat carries `acceptedSeq` + `outstanding`, the bus reports `in_flight`, eligibility accepts an outstanding seq still in flight; K3b unchanged | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0080](0080-monitor-jpeg-crates-and-composite-order.md) | Program monitor helper: `fast_image_resize` + `jpeg-encoder`, checkerboard composite at source size before the bilinear downscale | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0081](0081-unpremultiply-threading-and-bench-harness.md) | Un-premultiply on one thread at 1080p (1.3–1.4 ms), two threads above; plain `harness = false` bench, no criterion | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0082](0082-ndi-trait-shape-and-lane-integration.md) | NDI trait shape (`NdiApi`/`Runtime`/`Sender`, owned `Frame`, `fake` feature) and how NDI lanes join M1's lane set (live `Lanes`, one conversion per distinct row, derived rows for a held paint, 1 s idle poll, sender-named K5 events) | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0083](0083-ndi-runtime-macos-install-location-and-source-names.md) | NDI runtime detection tries the macOS install location after grafton's search and lists it as searched; sources matched by advertised `HOST (name)` | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0084](0084-ndi-pixel-checks-use-a-tolerance.md) | Receiver-side pixel checks over NDI use a per-byte tolerance and report the measured error; byte equality only where there is no codec | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0085](0085-mode-a-paint-to-slot-pinning.md) | Mode A paint-to-slot pinning: selection stated as arrival windows (sequence unchanged, `stale` counted), ring stamp after the copy, begin-frames first on the UI thread, compositor pin `--run-all-compositor-stages-before-draw` gated by `NOPLAYOUT_CEF_PIN_FRAMES` (off until the Aqua run); slot tag and strict discard rejected | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0086](0086-mode-b-phase-locked-selection-boundary.md) | Mode B: cut-off phase-locked half a period from the paints' arrival phase (per-slot EWMA, coherent re-lock, one-period wrap with P/8 hysteresis, burst fallback); the 900-slot hysteresis removed | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0087](0087-timing-thread-policy-variants.md) | Timing-thread policy as a measured variant: `NOPLAYOUT_RT_POLICY=qos\|tc-pacer\|tc-both` (default `qos`, CI unchanged), budget P/4, result logged, kit `S1A_VARIANTS` records it per row; supersedes 0071's last word | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0090](0090-engine-output-health-mapping.md) | Engine-side output health: one `outputs` module, configured sender rows before stats (`off` / `error` + "NDI Runtime not installed"), `rate_fps` over the 1 Hz interval, stale stats read 0 fps | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0091](0091-monitor-relay.md) | Monitor relay: one socket per channel across output respawns, a `watch` cell per source (newest wins), one credit per stored frame, `no_signal` once per silence; preview cell without a publisher until M3 | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0092](0092-test-pattern-embedded-reserved-layer.md) | Test pattern: package embedded in the engine and served at `/builtin/test-pattern/`, reserved layer 999, on/off = `load`+`playAction` / `dispose` through the host bus | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0093](0093-webview-ui-routes-token-query-and-app-relay.md) | UI routes from the webview: `?token=` on the monitor WebSocket, "Check again" relayed by the app (no CORS), allow-listed `ndi.video` link opening without a plugin | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0094](0094-receiver-side-oracle.md) | Receiver-side oracle: `noplayout-oracle receive` (same binary), KEY paired by timecode plus `fillKeyTimecode`, arrival gaps, the alpha round trip by declared fill type with KEY alpha from luminance, report = dump keys + `receiver`; evidence in two layers (in-process NdiSink faults, end-to-end with strict timing rows only in Aqua); SpeedHQ white-level finding, threshold not widened | proposed (accepted when Caleb approves the PR); round-trip finding decided by D-036 (ADR 0103) | 2026-11-30 |
| [0095](0095-injection-7-in-the-fixture.md) | Injection 7 (frozen time base) is the fixture's: `freeze {frames}` custom action on `frame-oracle` | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0096](0096-s7b-receiver-process-and-k5-k6-timing.md) | S7b: the receiver is a separate `noplayout-oracle receive --stream` process; t0/t1 for K5 stuck and K6 at the receiver; FILL + KEY with no dump; same-name second sender tried from the harness (informational) | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0097](0097-m2-timing-kit.md) | M2 timing kit: `m2-timing.command` + `RUN-*.command` wrappers, `REFERENCE=1` refused outside Aqua, S1b row order (formats as rates at 1080p until M4), kit ships the fault-inject output and the receiver test executables | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0098](0098-s3-monitor-cost-method.md) | S3 method: per-process CPU at 1 and 4 channels, taps' counters from the 1 Hz stats, `--bench-monitor` as the labelled stand-in for the second 480×270 stream | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0100](0100-ndi-runtime-6-3-2-is-enough.md) | NDI runtime 6.3.2 is enough for M2 (grafton-ndi 3.0.0 supports it; noPlayout never uses the timecode synthesizer 6.4 fixed); the mini stays on 6.3.2.0 | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0101](0101-late-frames-hover-time-formatted-in-the-ui.md) | "Sending · late frames" hover: the output process puts `A frame took ⟨n⟩ ms to send at @⟨utc_ms⟩` in `detail`; the UI formats the local clock (no time-zone code in Rust, like `last_drop_utc_ms`) | proposed (accepted when Caleb approves the PR) | 2026-11-30 |
| [0102](0102-renderer-chromium-background-services-off.md) | Renderer: Chromium's background services off in the browser process (background networking, component updater, sync, default apps, first run, domain reliability, metrics upload, on-device model performance class, `disable-features` merged with `OptimizationGuideModelExecution,OptimizationHints,MediaRouter`), logged at start; `late begin-frame` lines and a stamped 1 Hz stats line under `NOPLAYOUT_RENDERER_STATS`, which the oracle run scripts now export; `s1a-attribute.py` reads them | proposed (accepted when Caleb approves the PR) | 2026-12-01 |
| [0103](0103-differential-alpha-round-trip-at-the-receiver.md) | Alpha round trip at the NDI receiver is differential (D-036): `noplayout-oracle send-ref` is the plain reference sender, `receive --alpha-reference` holds each sample within 1 LSB of the reference's mean error at the step, either side, a mismatched reference is refused, the kit runs the references first; the dump path's 1 LSB bound unchanged; pass criteria, how to run, known limitations | proposed (accepted when Caleb approves the PR) | 2026-12-01 |
| [0104](0104-d038-repeat-cap-in-the-judge.md) | D-038 in the judge: `RepeatBar::D038FirstAir` (mode A, 60000/1001, macOS arm64 judge only) allows 3 repeats per 35,964 judged slots, `partial` in the report; every run-3 mode-A repeat attributed to CEF (paint miss or UI-thread stall; the 30 s task is `segmentation_platform`, now off); the lag band untouched and explained; the CEF pump guard (`NOPLAYOUT_CEF_PUMP_GUARD_US`, kit `+guard`) off by default. Amended 2026-12-03 for D-039 (hold + matched catch-up = one event, `skipsUnpaired`), D-040 (that row's band judged between events) and D-041, with the re-judge of runs 2 and 3; and for D-042 (pairing on the net lag return across the event window, one late-stamped lead frame at most, P/4 tolerance) with the trace-row re-judge; and 2026-12-04 for D-044 (on that row a counted event's own step errors are not counted again: `stepErrorsJudged = stepErrors − stepErrorsInEvents`) with the re-judge of runs 2–6 (run 6 passes, pending D-043) | proposed (accepted when Caleb approves the PR) | 2026-12-02 |
| [0105](0105-renderer-disables-the-macos-code-sign-clone.md) | The renderer disables Chromium's macOS code-sign clone (`MacAppCodeSignClone`) | proposed | 2026-11-28 |
| [0106](0106-cef-pump-guard-on-by-default-arrival-gaps-placed.md) | The renderer's CEF pump guard is on by default (`NOPLAYOUT_CEF_PUMP_GUARD_US=0` turns it off; kit `+noguard`): S1b run 5's mini A/B on the D-038 row cleared the 15 s late begin-frames (6 step errors, band 7.13 → 0, 1.72 ms) with no held slot; the receiver places every arrival gap (`arrivalGapAt`, `arrival gap:` log line, `arrivalUs` in frames.csv); whether same-host `arrivalGaps` counts against the first-air row is left to Caleb (bench with a second machine recommended) | proposed (accepted when Caleb approves the PR) | 2026-12-04 |
| [0107](0107-begin-frame-lead-1-25-periods.md) | The renderer's begin-frame lead becomes 1.25 periods (`NOPLAYOUT_BEGIN_FRAME_LEAD_PERIODS` unset → 1.25; kit `+lead100` for the old value): S1b run 7 (`RUN-LEAD-AB`) read the pump guard's paint cliff directly (both default-lead repeats: a deferral of the whole guard, 11.0/10.7 ms, and a paint +2.70/+2.63 ms after the cut-off) and at 1.25 an edge deferral carried its paint 1.6 ms before the cut-off; the Chromium 2-slot stall is its own species and stays open. **Accepted as D-047 (Caleb, 2026-12-05)**: code default 1.25 (`DEFAULT_BEGIN_FRAME_LEAD_PERIODS`), kit scripts 1.25, `+lead100` the old value; D-043 run 3 (two minis, 1.25) passed with 0 repeats and 0 arrival gaps; Robin's finding on the 10 ms pump (CEF `MessagePumpExternal::Run` busy-spins its slice, `Quit()` a no-op, no switch) cited in 0106 and 0107 | accepted | 2026-12-05 |
| [0108](0108-m4-identities-and-module-layout.md) | M4 identities and module layout: channel ids are slot strings `"1"`–`"4"` (OGraf `rendererId`, RossTalk framebuffer n = channel n+1), the shared `channelspec::ChannelSpec` and its change classifier (none / output reconfigure / restart), the eight product formats, layers 1–998 (999 = test pattern), one `noplayout-core` module per concern | proposed (accepted when Caleb approves the PR) | 2026-12-05 |


| [0109](0109-settings-document-resource-api.md) | Settings v1, shared validation, revisioned API, actual running resource plans and undo leases, rebindable HTTP scope/token enforcement | proposed (accepted when Caleb approves the PR) | 2026-12-05 |
| [0110](0110-settings-filesystem-faults-migrations.md) | SettingsFs, rename as commit point, last-good/startup recovery, cfg(test) fault and power-cut model, backed-up migration framework, explicit Windows write-through rename | proposed (accepted when Caleb approves the PR) | 2026-12-05 |

| [0111](0111-show-document-and-take-ids.md) | Show document v1, contiguous group blocks, pinned actions, strict validation and transactional Take IDs (assignment, conflicts, paste remaps, renumber/swap with following keys) | proposed (accepted when Caleb approves the PR) | 2026-12-05 |
| [0112](0112-rundown-undo-journal.md) | Rundown undo/redo: snapshot inverses, 200-transaction bound, 500 ms per-item/field typing coalescing, no playout undo | proposed (accepted when Caleb approves the PR) | 2026-12-05 |


| [0113](0113-serialized-channel-manager.md) | Serialized channel lifecycle, checked completion, isolated health/monitor resources, journal-preserving restart and environment startup specs | proposed (accepted when Caleb approves the PR) | 2026-12-05 |
| [0114](0114-output-configuration-acknowledgement.md) | Configure-only correlated OutputConfigured acknowledgement, five-second wait and verified rollback; no per-frame change | proposed (accepted when Caleb approves the PR) | 2026-12-05 |

