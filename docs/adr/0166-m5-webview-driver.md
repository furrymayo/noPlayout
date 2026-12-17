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
failure selects the round-2 D6 manual-picker fallback. The launcher asks the operator
to choose the named generic input in the existing native picker and explicitly confirm
or cancel. Atomic, request-id-bound files coordinate only this owned test run; neither
path injects a FileList or authors through an API. Each action/result retains its
system-events/manual path, and the launcher retains manual confirmations/cancellations.
No Studio picker probe is permitted; the first native exercise is Caleb's M2 kit run.

D7 locators use `panel-test-id::control-test-id`, exact attribute equality at both
levels. Missing/ambiguous panels fail; U1/U2 ids are unchanged. Image creation starts
the picker waiter BEFORE clicking Add image and waits for exactly one new tree entry.
F2 explicitly enables and reads back shrink-to-fit and the twenty-digit box width;
the nominal width comes from the reviewed bundled Barlow TTF's hmtx/em metrics.

The r6 native recorder uses D15's actual ZIP folder picker, not the obsolete browser
anchor hook. Each fixture gets its own fresh input/destination directory. The feature
result handler retains only the fixed native output basename, with canonical/no-symlink
checks, a valid ZIP container, the existing 2 MiB bound and create-new writes. It adds
no path/byte-reading IPC or capabilities. A passed authoring report
requires both the retained export and the final download control action. Reports and artifacts
use create-new writes; an old failure cannot be overwritten. The operation bound is 300 s,
not a playout timing tolerance. These result commands exist only in the feature build while a
compiled scenario is active. No capability or credential policy is changed. The new
operator fallback prompt is provisional wording, listed for Usopp review.

The r6 registry wires F1–F7, dedicated linked-F4 binding/unit selectors and the seven
PLAN behaviour cases. F7 records In/Out opacity tracks and a Step track, not just a
lower-third inventory. List and Choice authoring create editable values; image
creation waits for the real new tree item instead of clicking a hidden file input.
Behaviours assert grid/safe positions, lock/hide results, the forbidden-font message,
the Coded-only pane and the import issue list, then export a reference-bearing draft;
the controller separately rejects editor/reference state and image bytes in that ZIP.
Derived rejection inputs never alter a pinned fixture or font. These are compiled
recordings, not a claim that their physical WKWebView execution passed.
TODO(M5-K): independent receiver capture/reference sender depends on R's missing
canonical-evaluation timeline patch hook. No ordinary export is post-painted to fake
identity. Physical native authoring/picker/behaviour runs remain Caleb's M2 gate.
The earlier real Tauri bootstrap passes. D6 holds native scenario/picker exercise for
Caleb's M2 run; this round's protocol/DOM tests never run System Events or a Studio probe.

## Alternatives considered

API authoring, reducers and prebuilt documents bypass the requested UI proof. A generic eval
command expands authority. A standalone mocked page proves neither the embedded App nor
WKWebView. These are rejected. Rollback: omit K's additive commits and ordinary builds remain
unchanged; no persisted data migration.
