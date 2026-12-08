# 0148. Real-window authoring scenarios, lossless preview and receiver-side M5 acceptance

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §7 M5 F1–F7 and editor tests, §2.13.6, §6.1/6.2, §8; D-019/020/021/027/031/036/041/053; ADRs0064,0094,0135,0144–0147,0149

## Context

macOS Tauri uses WKWebView, not a WebDriver-supported webview. The M4 System Events kit
proves keyboard operation but complex timeline drags, file choices and dynamic properties
need a deterministic UI driver. API-building documents would NOT meet “built in the editor
with no code, by a scripted UI test driving the Tauri window.” A program JPEG is not the
lossless editor oracle and a metadata timestamp alone does not identify the displayed NDI frame.

## Decision

1. K adds opt-in app feature `m5-acceptance` and a test-only scenario driver loaded INSIDE the
   actual Tauri webview of the isolated kit app. The driver queries real DOM controls, dispatches
   keyboard/pointer/input/change gestures through their normal handlers and waits for visible
   state/API read-back. It never calls document-store reducers, imports JSON into the store,
   injects SVG/canvas content or invokes a special document-creation backend. All F1–F7
   authoring steps therefore exercise the same controls/network/store code as a non-coder.
   Test source code driving a UI is not “coding the graphic.” U supplies stable test selectors,
   meaningful control labels and deterministic pointer coordinate transforms. K records each
   action, selected control/value, visible outcome and the final saved document hash.
2. The app feature accepts only compiled-in scenario ids and result collection for its owned
   test window; no generic eval command, arbitrary file path or remote script API. Normal
   builds contain neither driver nor feature bootstrap, verified by artifact/source tests.
   Startup activation and response paths stay local to the isolated test process; no auth
   bypass in the engine. Scripted DOM gestures are synthetic and may not grant browser user
   activation. Native file pickers get one System Events path where required; if that is
   unworkable, return to Caleb (options in package plan), not a hidden API fallback.
3. Use M4's permission preflight, owned-window identity capture and cleanup discipline:
   Automation/Accessibility/Screen Recording checks before starting a run, no permission
   prompts mid-scenario, captured window PID/bounds matching the owned app, screenshots only
   of that window. Keep the M4 evidence/fixtures byte-identical. This is a new M5 kit and profile,
   never a reused live M4 profile or the operator's production app/engine. noComms keeps running.
4. Each scenario starts from New graphic and builds through visible controls, Save and Export.
   Exported document/schema/inventory are then read for verification, not for authoring. Import
   the artifact via the real library API, create rundown items, and PLAY it through the normal
   engine/NDI output. That API use is explicitly after the authoring proof and is permitted
   for playback setup. Forbid any “headless API authoring = UI scenario passed” shortcut.
5. K owns F1 shapes (flat/gradient/border/radius/masked Group), F2 text (tracking/3 alignments,
   40chars in20char box, shrink and overflow), F3 images (contain/cover/stretch and bound image
   changed live), F4 four clocks, F5 all7 field defaults/types/bindings with live API changes,
   F6 In/Step1/Step2/Out, two easing presets/custom curve, update/jump/set-field and scrub parity,
   F7 lower-third plus third-party smoke. At least5 named points PER F6 segment: start, quarter,
   half, three-quarter,end; commit point names/times before running, not choose nice frames
   after seeing failures. Editor behaviour scenarios additionally prove snapping to grid/safe,
   reference absence, lock/eye, forbidden font warning, coded lock and full invalid-import list.
6. Editor oracle capture is ADR0145 full-raster LOSSLESS PNG with revision/request/segment/time
   identity, correct fonts/assets ready, no handles/guides/reference. Static fixture rest frames
   use two fresh matching observations; do not compare relay cache. F6's MOVING frames use a
   test-only pixel patch drawn from the runtime's SAME single sampled evaluation time into
   the actual paint, encoding fixture/version/action/segment and timeline microseconds. K
   decodes it from received pixels. Then seek the editor to that decoded time for the reference
   image; compare the content regions, with ONLY the predeclared oracle patch region excluded.
   Keep expected named target, decoded actual time and distance in the report; a frame outside
   one nominal frame of its target fails time association, never nearest-picture cherry-picking.
   Terminal frames are held and explicitly identifiable; an OUT artifact must be captured before
   instance disposal removes it. The observer/patch wrapper is test-only and cannot appear in
   ordinary exported packages. Runtime bytes underneath remain identical preview/export.
7. The NDI receiver is the existing independent oracle process extended by K, not a screenshot
   of Studio Monitor or the monitor JPEG. Read actual raster/rate/alpha/timecode, match FILL+KEY
   by timecode, and decode the pixel patch rather than trust NDI metadata or an HTTP result.
   Convert receiver/reference to the same declared premultiplied RGBA representation before
   comparison, no scaling/JPEG/keyer background. Store reference, received, delta heatmap,
   per-plane identity and measured max error. A frozen previous document, wrong field, old
   revision, time mismatch and missing KEY must all fail synthetic controls.
8. Shapes retain the literal PLAN ±2LSB per component for ALL compared shape pixels, including
   edges/alpha; no percentage pass, erosion, blur, text mask over shape defects or inherited
   M4 JPEG tolerance. Proposed text/image tolerance is ALSO ±2LSB at identical raster/CEF/fonts
   initially, no added mismatching-pixel allowance. That is stricter than borrowing ADR0064's
   old golden budget. If text/codec differences prevent it, retain raw evidence and STOP for
   Caleb; K cannot adopt another threshold. D-036's differential alpha-ramp ruling is not
   blanket permission to loosen M5's different shape comparison. Codec-only errors still
   fail the literal M5 bar until Caleb decides otherwise.
9. F4 checks internal count-up M:SS and countdown M:SS/SS.t plus held Number-data milliseconds.
   Capture at0/10/65s with actual sampled evaluation time and correct displayed-unit rounding.
   Reuse existing S7 receiver recovery harness for K1, forced cold, kill→rebuild→wait60s→second
   kill; assert Exact before each kill, exact countdown after each restore, no time shortfall
   flag. R adds the checkpoint/load-frontier/forged-frontier/out-of-order CEF cases; K invokes
   those same tests rather than duplicate their state machine. Existing K1/K7/outage/continuity
   thresholds remain unchanged. A test-only no-checkpoint setting suppresses scheduling only
   in that test, not a production threshold or longer grace period.
10. F7 uses MIT SuperFly ograf-server pinned to
    `7a5bc8876d434df1cc3d05624c865aa8dfab39d2`, from Robin's finished foundations/A2 research.
    K records source archive hash, licence path, locked dependencies and base-image digest.
    Linux CI runs the container with an actual browser renderer registered, then its upload
    and control API sequence load/play/step/update/custom/stop; assert nonempty expected pixels,
    transitions/data and zero console errors, not just HTTP200. No noPlayout host/time extension
    may be present in that browser. The source pin is selected here; executable recipe/runtime
    conflict resolution comes from Robin t_560b50e4. Use existing Playwright pin, no new npm
    dependency. Local Docker unavailability is unexercised/blocked, not a simulated smoke pass.
11. K adds `cargo xtask kit-m5`, reusing packaging helpers but retaining the old `kit` command.
    Stage a separate M5 artifact with launchers RUN-M5-AUTHOR, RUN-M5-NDI, RUN-M5-RECOVERY,
    RUN-M5-COLOAD and RUN-M5-THIRDPARTY plus README/results manifest. Operator destination is
    specified outside tracked files in the package plan. No production profile, existing M4
    launcher or noComms configuration is touched. Verify every script/static dependency in
    the assembled archive, exact head/binary identity and runtime files before KIT READY.
12. Results are pinned to one run directory at start (survive date change), with phase/action
    JSONL, UI-window PNGs, documents/exports, editor/receiver PNGs, deltas, raw metrics, redacted
    logs and machine-readable verdicts. No tokens/credentials/raw profiles in kept results.
    Separate authoring, package validation, NDI, recovery, third-party and co-load verdicts.
    Each row is passed/skipped(reason)/not-yet-exercised; no absent runtime or fake receiver
    counts as passed. Kit finishes with real exit code; retries retain failures and reasons.

## Acceptance ownership and limits

The M2 Aqua/noComms run is binding; Studio or CI captures prove functionality only. CI all4
lanes builds and runs unit/schema/scenario logic tests; Linux runs real CEF where required;
macOS informational conformance follows D-027, not a new blanket waiver. Windows/Linux
hands-on F1–F7/editor runs remain pending(D-031) until M6 Windows/Linux. Usopp must review
actual built Edit screens at the integration head; technical pixel checks do not approve UX.

No M3 web outputs or M4.5 data-source controls ship here. Numeric pixel/time/resource bars
are explicit and cannot be quietly relaxed when a run fails. A0 delivers this harness design,
not screenshots, built fixtures, NDI frames or a claim that a mini run already happened.

## Alternatives considered

API-generated documents bypass authoring. tauri-driver on macOS cannot drive WKWebView.
System Events alone is a viable fallback but slower/brittle for the timeline; the chosen
in-webview scenario still drives real controls in the actual app. A generic test eval endpoint
or production-accessible scenario hook would extend authority and is rejected.
