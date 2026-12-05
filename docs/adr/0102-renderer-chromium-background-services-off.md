# 0102. Renderer: Chromium's background services off in the browser process; the renderer's own lateness lines; the kit records both

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-01
- **Deciders:** renderer-quiet worker (Claude Fable 5.1) on brief F (t_39294c1e); the S1a
  attribution finding is Franky's (reference run 2)
- **Related:** PLAN.md §2.4, §5.5, §5.6, §8.1; ADR 0071, 0085, 0087 (variants and the decision
  rule), 0093 (the NDI relay goes through the app, not CEF), 0101 (the `@⟨utc_ms⟩` stamp);
  `docs/spikes/S1a-paint-pacing.md` §"Reference run 2";
  `docs/spikes/results/s1a-attribution-m2mini-20261201T111840Z.txt`;
  `crates/noplayout-renderer/src/cef_host.rs` (`QUIET_SWITCHES`, `merge_features`),
  `crates/noplayout-renderer/src/main.rs` (`LateLines`), `scripts/dev-oracle-run.sh`,
  `scripts/dev-ndi-oracle-run.sh`, `scripts/s1a-attribute.py`

## Context

Reference run 2 on the M2 mini (2026-12-01, Aqua, 10 minutes per row, three variants) fails
every S1a row, and every residual event is attributed. The pacer is not in the residual
(`tc-pacer`: 0 timecode errors, `late max` 0–9 µs in all four rows) and neither is the selector
(`stale` 0, `relocks` 0–1, `bursts` 0–2). What remains is the renderer process's UI thread being
busy for 5–60 ms at moments that are Chromium's, not the page's:

- **t+179.5 s in all 12 rows**, log-confirmed: both browser processes (active and standby) start
  Chromium's `on_device_model` service (`gpu_blocklist.cc: Unable to get gpu adapter`, then
  `service_client.cc: Unexpected on_device_model service disconnect … Error loading backend`).
  A 59.94 `qos+pin` loses 2 holds and 4 step errors to it, `tc-pacer+pin` a step error, B 59.94
  `qos` 2 holds.
- **t+29.8 s in 10 of 12 rows and t+4.8 s**: deferred start-up work. The renderer's cache fills
  with `Safe Browsing`, `component_crx_cache`, `OptimizationHints`,
  `OptimizationGuideModelsManifest`, `PKIMetadata`, `WidevineCdm`, `FirstPartySetsPreloaded`…
- a 30 s cadence (119.5, 269.5, 359.7, 419.6, 479.5 s) plus a few singles, unattributed because
  the kit ran without `NOPLAYOUT_RENDERER_STATS` and the renderer's own lateness line was absent.

CEF 156 runs the Chrome runtime, and the renderer passed none of the switches that turn Chrome's
background services off: today `no-startup-window`, `noerrdialogs`, `hide-crash-restore-bubble`,
`use-mock-keychain` and the gated pin (ADR 0085).

Where the 3 minutes come from (Chromium 156.0.8078.100, the version inside CEF 156.0.31):
`PerformanceClassifier::ScheduleEvaluation` (`components/optimization_guide/core/model_execution/
performance_class.cc`) posts `EnsurePerformanceClassAvailable` after
`GetOnDeviceStartupMetricDelay()`, which is `base::Minutes(3)` (the `on_device_startup_metric_delay`
param of `LogOnDeviceMetricsOnStartup`, `optimization_guide_features.cc`). The evaluation launches
the `on_device_model` utility service to benchmark the device; CEF ships no ChromeML backend, so
the service fails to load it and disconnects, and the browser's UI thread carries the launch and
the teardown. The classifier is **complete at construction** when the command line carries
`optimization-guide-performance-class=<n>` (`kOverridePerformanceClassSwitch`), so nothing is
scheduled.

## Decision

1. **Switches, browser process only.** `on_before_command_line_processing` appends, when the
   process type is empty (the browser; Chromium hands `--disable-features` to the processes it
   launches itself, and the helpers' lines are otherwise left alone):

   | Switch | Confirmed in | What it stops |
   |---|---|---|
   | `disable-background-networking` | `chrome/common/chrome_switches.h` ("Disable several subsystems which run network requests in the background"); the variations service takes it (`chrome_metrics_services_manager_client.cc`) | variations seed fetches and the other background requests |
   | `disable-component-update` | `chrome_switches.h`; `chrome_browser_main.cc` skips `RegisterComponentsForUpdate()` on it | WidevineCdm, OptimizationHints, PKIMetadata, FirstPartySets, CRLSet, SSLErrorAssistant… components and the `component_crx_cache` |
   | `disable-sync` | `chrome_switches.h` | the sync service |
   | `disable-default-apps` | `chrome_switches.h` | default app installation on first run |
   | `disable-domain-reliability` | `chrome_switches.h` ("Disables Domain Reliability Monitoring") | the domain reliability uploader |
   | `metrics-recording-only` | `chrome_switches.h` | metrics upload (recording stays local) |
   | `no-first-run`, `no-default-browser-check` | `chrome_switches.h` | first-run tasks, the default-browser probe |
   | `optimization-guide-performance-class=8` | `performance_class.cc` (`kOverridePerformanceClassSwitch`); `8` is `OnDeviceModelPerformanceClass::kGpuBlocked` (`optimization_guide_enums.h`), the class Chrome for Testing assumes | the 3-minute benchmark that starts the `on_device_model` service; on-device model downloads |
   | `disable-features=` + `OptimizationGuideModelExecution,OptimizationHints,MediaRouter` | `optimization_guide_features.cc` (`kOptimizationGuideModelExecution`, `kOptimizationHints`), `chrome/browser/media/router/media_router_feature.cc` (`kMediaRouter`, checked by `MediaRouterEnabled`) | the on-device model execution path, the hints store and fetcher (the `OptimizationHints` directory), Cast/DIAL sink discovery and mDNS |

   Every name was also checked as a string in the libcef 156 binary (`strings` on the framework
   in `target/cef`): a switch Chromium does not know is simply absent there, and the guesses
   were dropped that way (`disable-client-side-phishing-detection` and
   `safebrowsing-disable-auto-update` no longer exist in 156; `media-router=0` is gone, the
   feature replaced it). Chromium prints nothing for an unknown switch, so the binary's string
   table is the check.

2. **`--disable-features` is merged, never replaced.** CEF itself puts
   `GlicActorUi,AutofillActorMode,LensOverlay,KillOnInvalidNavigationHeaders` there before the
   application sees the command line (`chrome_main_delegate_cef.cc`). `merge_features` keeps
   every existing entry, adds ours once each (matched by feature name before any `<trial` or
   `:params` suffix), then the switch is removed and re-appended with the merged value (Chromium
   reads the last value of a repeated switch; CEF's own merge does the same). Unit-tested.

3. **One line at browser start**, before CEF initialises:
   `noplayout-renderer: chromium switches: <names>, optimization-guide-performance-class=8,
   disable-features=<merged> (merged with: <what was there>)`, so the kit's `engine.log` proves
   what ran.

4. **Renderer lateness evidence** (`NOPLAYOUT_RENDERER_STATS` set):
   - the 1 Hz stats line ends with `, late lines suppressed N @<utc_ms>` (Unix milliseconds, the
     form ADR 0101 uses), so a log reader can place it beside the engine's UTC timestamps; the
     renderer's stderr lines carry no timestamp of their own;
   - one line per begin-frame issued later than P/4 after its deadline, formatted after the
     begin-frame is sent: `noplayout-renderer: late begin-frame: +<us> us after due @<utc_ms>,
     last iteration handled <ms> ms, pump <ms> ms ago` (the previous loop iteration's handling
     time and the age of the last `do_message_loop_work`, the two numbers the loop has at that
     point). P/4 is the mode-A step check's allowance (PLAN §5.5), so every line is an event
     the oracle can see. At most 20 lines in any one-second window; the rest are counted into
     the next stats line. The threshold and the limiter are unit-tested on a fake clock.

5. **The kit records it.** `scripts/dev-oracle-run.sh` and `scripts/dev-ndi-oracle-run.sh` export
   `NOPLAYOUT_RENDERER_STATS=1` to the engine they start (the renderer's stderr is the engine's,
   so the lines land in each row's `engine.log`). `scripts/s1a-attribute.py` reads the two
   shapes: per row `renderer` (stats lines, late lines, their max, lines suppressed) and
   `renderer_late` (each late begin-frame on the row's clock); per oracle event
   `renderer_late_within_1_5s`, beside `chromium_stderr_within_1_5s`.

6. **Not switchable, stated.** Safe Browsing has no off switch in Chromium 156 (the
   `safe-browsing-*` / `safebrowsing-*` switches are test knobs and the enhanced-protection
   opt-in); it is the per-profile pref `safebrowsing.enabled`, and client-side phishing detection
   runs only under it. Turning that pref off through `CefRequestContext::SetPreference` is a
   possible follow-up, not a switch and not in this PR. Its database updates are background
   networking; whether the `Safe Browsing` directory still appears is in the listing below.

## What must not change, and how it was checked

- **The OGraf host page loads from the engine's loopback port.** Only background networking is
  off; the after-run row loaded `fixtures/frame-oracle`, painted at the source rate and the
  oracle decoded every frame (0 unreadable, 0 tears, 0 KEY mismatches).
- **The NDI "Check again" / link relay** (ADR 0093) goes through the app, not CEF: no code in
  its path changes.
- **The mock keychain and the pin switch** are appended as before; the after-run log shows
  `compositor pin (NOPLAYOUT_CEF_PIN_FRAMES) on`.
- **Mode A begin-frames** (`SendExternalBeginFrame`), the paint probe and the hang faults K3/K4
  are the same code; `due.take` now returns the lateness it already measured. The renderer
  smoke and the local S7a lane were run on this head: S7a on the integrated kit build
  (`m1-61-ga3a376f`, dev box, 2 runs per kind, 20 s static scene, provisional): K1, K2, K2g,
  K3a, K4 and cold all restored (K2g-static detected, detection-only by design), 18 cases
  with 0 failures, static-scene control clean. The mini's `RUN-S7A.command` is the binding run.

## Consequences

- Chromium runs with its default feature states (no variations seed), records metrics locally and
  uploads nothing, installs no components: the renderer never updates CRLSets or PKI metadata.
  It loads one page from the engine's loopback port, so that is acceptable and stated here.
- `optimization-guide-performance-class=8` declares the device GPU-blocked for the on-device
  model: no model download, no benchmark. Nothing in noPlayout uses the on-device model.
- The two scripts write about one renderer line per second more into `engine.log`, plus the late
  lines (bounded at 20 per second).
- **Local check, provisional** (Mac Studio dev box, Aqua Terminal, A 59.94, 4 minutes,
  `tc-pacer+pin`, both runs on the same shared machine; `dev-oracle-run.sh` writes the dump to
  disk here, which shows as `submit_blocked` and timecode errors the mini's rows do not have):

  | | rep / skip / tc / step / band (limit 4.2) | `on_device_model` lines | cache directory |
  |---|---|---|---|
  | before (52b7cf0) | 49 / 100 / 53 / 11 / 24.9 | 4 at t+179.7 s (both renderers) | 36 entries, 139 MB: `component_crx_cache`, `OptimizationHints`, `OptimizationGuideModelsManifest`, `Safe Browsing`, `PKIMetadata`, `WidevineCdm`, `FirstPartySetsPreloaded`, `Variations`… |
  | after (this ADR) | 17 / 68 / 66 / 13 / 157.0 | **0** | 15 entries, 13 MB: no `component_crx_cache` contents, `OptimizationHints`, `PKIMetadata`, `WidevineCdm`, `FirstPartySetsPreloaded`; `Safe Browsing`, `OptimizationGuideModelsManifest` and `Variations` (empty) still created |

  The after row is not clean evidence either way and is not read as one: the oracle's events at
  t+179.5 s are gone (nothing between t+137.6 s and t+182.6 s; the one event at 182.6 s is a
  single 6.5 ms late begin-frame with no Chromium line beside it), but the row carries one
  2.6-second disturbance at t+217–220 s (9 holds, then 66 pacer slot skips) while `cargo clippy`
  and `cargo test` were running on the same machine for this branch's gates; the before row has
  the same kind of event at t+200 s (a 70-period gap). The renderer's new lines place every late
  begin-frame of the after row at +5.6 to +14 ms with `last iteration handled 0 ms`, i.e. the
  loop was idle and was woken late, not busy. The dev box cannot separate that from its own
  load; the mini run can.
- The mini run decides (S1a doc §"Next run (proposed)"): same head, Aqua, `REFERENCE=1`,
  `S1A_VARIANTS="tc-pacer+pin tc-pacer" SKIP_S7A=1 SKIP_MEMORY=1`. No threshold, tolerance or
  default variant moves on these numbers (ADR 0085 §Decision rule, ADR 0087 §4); the S1a default
  variant stays `qos`.

## Status after the mini run (2026-12-01, S1a run 3, kit m1-62-ga9d89a2)

Decided on reference hardware (S1a doc §"Reference run 3"): `on_device_model` 0 lines in all 8 rows
and no oracle event at t+179.5 s (the 3-minute task is gone; a single 5–10 ms late begin-frame is
still logged at t+179.6–179.8 s in the A rows and is absorbed). S7a on the same kit passed with the
11-28 numbers (S7a doc), so the switches cost recovery nothing. What remains is a start-up transient
(every residual event in all 8 rows inside t+60 s, with t+29.8 s in 6 of 8) and a 15 s cadence of
5–11 ms late begin-frames, all absorbed; neither is named yet. Two diagnostics-only hooks were
added for that: the late begin-frame line ends `pump N ms ago took M us` and the 1 Hz line carries
`pump max` (a long pump = held by a Chromium task on the UI thread; a short pump = not scheduled),
and `NOPLAYOUT_CEF_EXTRA_SWITCHES` appends whitespace-separated Chromium switches after this
ADR's set (for `--trace-startup=…`), each logged `(extra)` on the startup line; never set by the
engine or the kit rows. The decision between a settle gate and chasing the 30 s task is on the card.
