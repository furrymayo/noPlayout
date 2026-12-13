# S1 real-engine / WebKit acceptance

Run from this worktree on macOS, in the franky profile:

    . "$HOME/OrgWork/bin/shims/env.sh"
    bash scripts/s1-e2e.sh <new-empty-evidence-folder>

Each invocation is independent. For the card's three repetitions, invoke it separately
with the evidence folders ending in `e2e/run1`, `e2e/run2`, and `e2e/run3`.
Do not reuse a folder: the harness refuses to overwrite evidence.

Prerequisites: the pinned Rust toolchain, Node, the existing npm lockfile dependencies,
and Playwright's WebKit installation. `npm ci` is automatic only when node_modules is
absent. No new dependencies are installed. The runner builds the debug engine and
output executable, calls the existing `cargo xtask bundle` to build/bundle real CEF,
and builds the UI and OGraf host. It does not edit the kit tooling.

## Isolation and transport

The runner chooses a free port and creates a fresh `s1e2e-*` data directory in the
active franky profile's scratch folder. It never attaches to an existing engine.
A port race is a startup failure. It never uses the ordinary application data folder.

`--port` starts the engine's existing harness mode with one Main channel and its
normal output process. NDI stays configured: missing NDI Runtime is expected, but
CEF still renders and the program monitor receives frames. The test checks real
CEF paints and binary program-monitor frames before accepting row 1.

The browser fallback's origin is a build-time setting (`web/ui/lib/app.ts`), so the
runner rebuilds with `VITE_NOPLAYOUT_ORIGIN` set to the chosen port on every run.
Playwright serves only `/ui/**` from the supplied built dist directory, on the
engine's own origin. API, OGraf assets, events and monitor sockets are not mocked,
rewritten or intercepted. The real UI consumes the token via its existing query
parameter path; the token is read from the scratch data directory, never argv or
stdout. No traces/HARs are recorded.

The runner invokes this managed browser script:

    node web/browser-tests/s1-e2e.mjs --dist <dist/ui> --port <chosen-port> \
      --engine <debug-engine> --data-dir <empty-profile-scratch/s1e2e-...> \
      --out <new-empty-evidence-folder/report.json>

An optional `--token-file` changes where it reads the credential. The browser script
owns engine start, restart, SIGTERM and wait; it is not an attach-to-production tool.
The shell removes its data directory (including the token and private engine logs)
after completion. Only the report and screenshots remain as evidence. Interrupt
handlers stop only the owned child process; there is no process-name-based kill.

All six Basketball graphics are imported through the real internal ctl import path.
Staging excludes Finder metadata, matching the existing show fixture importer.
Imported hashes must exactly match the committed S1 preset; only generated library
identities are remapped in a scratch copy. The preset is opened through the API.
No committed fixture is modified. Channel 2's unused Timeout item remains in the
preset but is never taken; the tested scorebug targets Main.

## What each row checks

1. Off-air Home score +2 in the Variables panel: DOM and variables API show 2,
   no error toast/409, no on-air instance before TAKE. UI TAKE sends 2 to real CEF.
2. On-air +2: DOM and committed ctl inspect data become 4. The test measures from
   Playwright's response event to the successful inspect read using a monotonic
   clock; polls use the real internal ctl inspect endpoint rather than starting a
   CLI process on each sample. It asserts 100 ms plus one frame at the default
   59.94 Hz. Freezing holds 4 while DOM/variables/pending show 6; Update now sends
   6 and clears pending. An extra frozen-state screenshot is retained.
3. Set a non-default period and fouls through the UI, Start Game clock, OUT, wait
   at least five real seconds, TAKE. Sent data at the TAKE response agrees with
   the variable within one display unit; subsequent committed data and DOM retain
   scores, period and fouls. Game clock DOM, variables and inspect agree. Capture
   TAKE's data before waiting for animations: a later clock update is not its
   original TAKE sample.
4. Inject existing K1 ctl kill-renderer while on air, change the score through the
   UI during recovery, require a new active incarnation and current committed
   score/clock. Rundown returns to ON AIR and DOM matches.
5. SIGTERM/wait and restart the same engine/data directory with Game clock running.
   Reopen only if needed, reload the built UI, answer Restore through the UI.
   Score is retained and clock elapsed includes downtime, within one display unit;
   restored renderer data and the ON AIR DOM are checked too.
6. UI leader Start/Stop changes both clocks. Observe real variableChanged events:
   both UTC and monotonic operation timestamps must be identical for each pair;
   running start anchors also match. Shot reset restores 30 and keeps it running.
   UI Set to 0.4 then expiry stops Shot exactly at zero, leaving Game running.
7. UI tag-menu Unlink bakes Home score into typed data and removes the link. Give
   Away score a non-default value, delete it through Data sources, and verify
   typed engine data, absent link/variable, UI toast and the typed field/link affordance.

Every row has a screenshot; `report.json` includes individual verdicts, samples,
response-to-inspect latency, console errors and pageerrors. Any failed assertion
or pageerror gives a nonzero exit. Console errors are logged but not automatically
failed: deliberate restart and page navigation can close real sockets. The harness
continues other rows after a scenario failure. Review failed rows for product vs
harness failures; this package never fixes product code.

## What this does not prove

This is integration/state evidence, not timing qualification. The row-2 latency is
an observed control-response-to-engine-inspect upper bound, not click-to-paint or
wire-to-picture latency. CEF paints and monitor frames prove a real renderer ran;
inspect proves the committed data sent to it, not a pixel/OCR assertion of every
glyph. This does not qualify NDI, network delivery, frame pacing, drop/duplicate
rates, the ten-minute performance row, Windows, or the M2 mini. Timing/NDI acceptance
still belongs to the native mini run. The engine's deliberate missing-runtime
warning is not a test failure.
