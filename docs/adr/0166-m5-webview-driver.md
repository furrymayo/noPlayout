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

The compiled F1–F7 registry additionally runs in the ordinary App window through
`--m5-scenario`, retaining the ordinary engine lifecycle and commands. It requires an explicit
fresh M5 profile under task scratch or the fixed M5 kit work tree; the window uses incognito
storage. No generic script or document mutation command is registered. Only compiled input
asset names can reach the native picker. Automation/Accessibility preflight occurs before
authoring, and System Events is restricted to the sheet owned by this app's process. Permission
failure blocks the run; it does not trigger a file-injection or API-authoring fallback.

Test-only download observation captures the ordinary export anchor's actual ZIP Blob (bounded
to 2 MiB for these fixtures), avoiding the user's Downloads folder. A passed authoring report
requires both the retained export and the final download control action. Reports and artifacts
use create-new writes; an old failure cannot be overwritten. The operation bound is 300 s,
not a playout timing tolerance. These result commands exist only in the feature build while a
compiled scenario is active. No product wording, capability or credential policy is changed.

TODO(M5-K): recorded F1–F7 sequences still need integrated U/E/R controls and real export
identity/pixel assertions; behaviour sequences and picker delivery remain incomplete (see
STATUS.md). D1's linked F4 sequence is defined with seconds but awaits R/U1 integration.
The real Tauri bootstrap passes; native scenario/picker execution was blocked by the host's
command approval layer before execution. This is not a native-picker or authoring pass.

## Alternatives considered

API authoring, reducers and prebuilt documents bypass the requested UI proof. A generic eval
command expands authority. A standalone mocked page proves neither the embedded App nor
WKWebView. These are rejected. Rollback: omit K's additive commits and ordinary builds remain
unchanged; no persisted data migration.
