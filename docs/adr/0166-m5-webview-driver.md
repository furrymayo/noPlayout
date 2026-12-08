# 0166. Feature-gated real-webview DOM driver and bootstrap proof

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package K)
- **Related:** ADRs 0148, 0150; PLAN §7 M5 fixtures and editor behaviour

## Context

The frozen A0 has no Edit controls yet. A browser mock cannot establish delivery in WKWebView.
A driver inserted after Vite's HTML processing can accidentally ship an unbundled TS URL.

## Decision

The explicit `m5-acceptance` Vite mode adds a pre-HTML entry and a build marker. The app's
matching Cargo feature gates its native bootstrap module. The build script rejects mismatched
UI/app features in either direction. Ordinary builds import neither entry nor driver. An
executed two-build artifact test checks both marker and driver command bytes, not only source.

`--m5-bootstrap` on that feature build opens the real embedded App in an incognito Tauri window
with a separate application identity. It runs one compiled sequence: open the ordinary show
menu, observe New, close the menu. No engine is started; no discovery/profile/token read is
performed. This proves shell gesture delivery, NOT editor authoring, file selection or backend
work. Its only result command accepts bounded structured rows from its main window; no eval,
path, arbitrary scenario or remote script command exists. A 30-second operation bound exits
failure. Ordinary startup retains its original command set and lifecycle.

The reusable driver resolves exact `data-testid` attribute equality, rejects ambiguous,
disabled/inert/hidden controls, uses native input setters/input/change, pointer and key events,
and stops at the first failed action while retaining prior rows. Pointer coordinates are
normalized relative to the actual control bounds; U must supply their canvas coordinate seam.
Recorded gestures alone do not prove their business outcome: scenarios need explicit visible
assertions and saved/exported identity read-back. Synthetic gestures do not claim native user
activation; picker proof remains System Events work, not an API-authoring fallback.

## Verification and limits

RED: driver import absent; feature assertions absent. GREEN: DOM gesture tests and real native
bootstrap. First native attempt timed out because the injected entry was post-HTML and not
bundled; retained failure, fixed at Vite pre-HTML boundary, second real run returned three
passed rows. `scripts/m5/test-build.mjs` prevents this artifact error recurring.

TODO(M5-K): F1–F7 and behaviour sequences await U selectors/live controls, normal engine test
window wiring, native permission preflight and picker delivery (see STATUS.md). The bootstrap
is not a substitute for those tests. No product wording or Tauri capability changes.

## Alternatives considered

API authoring, reducers and prebuilt documents bypass the requested UI proof. A generic eval
command expands authority. A standalone mocked page proves neither the embedded App nor
WKWebView. These are rejected. Rollback: omit K's additive commits and ordinary builds remain
unchanged; no persisted data migration.
