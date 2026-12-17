# ADR 0188: vendored rfd patch: controlled, sheet-only folder picker

- Status: proposed (accepted when Caleb approves the PR)
- Date: 2026-12-16
- Scope: M5 U2 D16 desktop-native folder transfer
- Supersedes: ADR 0159 D15 item 1 and its Windows restriction in item 4; not the other D15 guarantees
- Related: [0159](0159-save-is-publication.md), [0146](0146-editor-api-and-publication.md), [0170](0170-bounded-ograf-import.md)

## Decision and approval

Caleb, 2026-12-16, relayed by Rayleigh on t_c92bcadf:

> on the export to folder decision, let's do the patch picker option now but then work to a native adapter if the patch picker seems to fail too much.

Vendor the published rfd 0.17.2 release unchanged as its own import commit, then maintain a minimal additive controlled-folder API and reproducible patch. This is the explicitly approved patch-picker option, not an unreviewed standalone platform adapter. Capability approval does not constitute code/unsafe review or PR acceptance.

All live origin heads (including origin/main) and local main were inspected using Git trees before selecting this number. 0163–0165 are used on the M5 branches. The maximum ADR found across the inspected refs was 0187; therefore the next free number is 0188. The exact checked-ref manifest is retained with the engineering R11 evidence.

## Provenance and compatibility boundary

`third_party/rfd-0.17.2/` is the exact registry release at pristine import `5af0da16110c13f9234e1a09dee0c45d1c7b50f6`, including published Cargo.toml, Cargo.lock and licences. Registry archive SHA-256 is `20dafead71c16a34e1ff357ddefc8afc11e7d51d6d2b9fbd07eaa48e3e540220`. Root `[patch.crates-io]` selects the relative vendor path while retaining the exact workspace dependency requirement. The root Cargo.lock removes only rfd's registry source/checksum lines.

The vendor is excluded from workspace members. Its test command selects its own manifest and unchanged published lockfile; its already-declared futures test dependency is not added to the application/workspace graph. See `third_party/rfd-0.17.2/NOPLAYOUT-PATCH.md` for the exact diff, unsafe inventory and upgrade procedure.

Existing rfd function bodies and APIs keep their behavior. Crate-private visibility changes expose the builder/backend helpers; additive Windows helpers avoid the original set_path helper's swallowed shell-item error and separate GetResult from display-name errors. No upstream sync/async implementation is redirected through the new path. Only the existing windows-sys dependency gains its Threading feature.

## Controlled operation

`rfd::controlled` is built on macOS/Windows only. `AsyncFileDialog::pick_folder_controlled` returns a Send future and cloneable Send+Sync dismiss handle. No explicit native parent (including a failed set_parent handle lookup) fails synchronously as NoParent before platform startup.

macOS has a separate sheet-only constructor, not ModalFuture::new. On main it checks NSApp.isRunning, the explicit owner's visible NSWindow, and absence of an attached sheet. It never reads mainWindow/windows().firstObject(), and cannot call run_modal. It starts only beginSheetModalForWindow:completionHandler:. Completion uses the same pure response mapper tested on the host: OK plus URL selects; OK without URL is Platform/result; Cancel distinguishes the dismiss flag; every other response retains its numeric code. Dismiss queues a main-thread action, never a synchronous main-loop wait, and uses the actual sheet parent to endSheet:returnCode:Cancel. The AppKit NSWindow bindings describe that sheetParent exists only through the live sheet attachment and expose endSheet:returnCode:; this exact completion path supplies the Cancel result. AppKit objects use the existing dispatch2 MainThreadBound wrapper and are released on main.

Windows preserves one spawned worker and upstream init_com STA lifetime. The existing IFileDialog wrapper retains its explicit owner HWND for Show. Every failing HRESULT is passed through the pure classifier with its exact stage: COM init, build, options, folder, Show, result, display name (and title). Only Show/ERROR_CANCELLED is cancellation; the dismiss flag distinguishes Dismissed. Dropped completion sender is ThreadLost, never None.

R1 (2026-12-16) supersedes the two-second closer lifetime: an accepted request must remain serviced even if the worker is delayed after its final request check and before Show. Reserve the closer before spawning any dialog worker; it sleeps on a condition variable while Running, wakes on Requested and posts WM_CLOSE every 50 ms until Done. Reserving it can fail only before any worker/dialog exists, returning the existing ThreadLost/spawn error with an optional numeric OS code. No new public API or error-kind decision is needed. The app-side dismiss call only changes state/notifies; it neither spawns nor joins a thread. Worker-spawn failure stops/joins the already-reserved closer. Normal finish changes phase to Done and joins the closer before the worker can exit or its thread id be reused. No cross-thread COM calls and no open-picker deadline are introduced.

Linux gtk3/portal paths are unchanged and native folder export stays disabled. Browser ZIP remains its export path; Reveal is unaffected on all platforms.

## App ownership and lifecycle

The D15 parent-obtaining seam still fails as pickerParent before calling rfd; Windows checks its native HWND and visibility through the shell-owned window, never a JS-provided pointer/label. The single-flight permit spans the entire native future. While choosing, a generation-scoped lease retains the dismiss handle. CloseRequested/Destroyed for main/Edit and ExitRequested/Exit request dismissal. A close racing handle installation is remembered and applied upon registration. Neither requesting dismissal nor closing the window releases single-flight before the result resolves.

NoParent/SheetUnavailable maps to pickerUnavailable; Platform/ThreadLost maps to pickerFailed. App diagnostics retain only allowlisted stage identifiers and hexadecimal numeric codes, no raw OS diagnostic or destination. Cancelled and Dismissed are distinct logged no-ops with no fetch, write or error dialog. Choosing clears after completion. No new UI cancel control is introduced; Windows uses the same existing export controls and wording path as macOS. Picker cause/platform wording is design-final from Usopp t_dd18dcb0, m5-wording §13 (capability/picker approved; strings not individually Caleb-signed); obsolete nativeMacOnly is removed.

D15's bounded post-selection fetch/write, one atomic publication decision, deferred cleanup/permit release, target protection, JS write watchdog and bounded Reveal remain unchanged.

## Verification and limits

Host tests cover synchronous NoParent, both platform-independent response classifiers, dismissal idempotence/done semantics, lost sender, real typed app causes, close/exit and late handle registration, held permit, and mounted platform/failure/dismissal states. Compiler-negative probes guard all uncontrolled sync and async picker/save methods. Existing D15 worker/filesystem/race/Reveal regressions remain.

Three non-ignored Windows controls share owned-window cleanup: (1) observe an actual visible top-level dialog on the recorded worker with the explicit owner HWND within ten seconds, then dismiss 500 ms later; (2) hold a barrier before the initial request check and dismiss without Show; (3) hold a barrier after the last request check for 2300 ms after dismissal, release actual Show and require its visible window to be observed before WM_CLOSE. Each requires real Dismissed and ended/joined worker/closer within the completion bound. Test-only visibility observation is sampled by the real native enumeration before posting close, not a simulated response. On failure cleanup releases barriers and closes/reaps owned resources, while retaining the failure. CI runs the vendor tests with visible lifecycle output. Hosted-desktop failure is required blocked evidence, never ignored or informational. Portable controls reproduce the expired closer and cover idle/request/done and typed reserve failure; a test-controlled reproduction is not evidence of a field hang.

Real AppKit sheet/dismissal and real Windows dialog execution are not simulated on the Mac host. K's M2 sheet/responsiveness steps remain required; the Windows bench additionally exercises native folder export → Cancel → pick → exists → close Edit while picker open, observing dialog closure and responsive app/engine. Passing pure or IPC-mocked tests is not either manual qualification.

## Switch triggers and rollback

Switch triggers to option 2 (native platform adapter), recorded by Rayleigh:
- (a) any app hang/freeze attributable to the picker, in the M2 kit, on the bench or in the field;
- (b) more than 2 review rework rounds on the patch itself;
- (c) an rfd upgrade the patch can't follow cleanly.

If a trigger fires, the adapter needs its own unsafe/platform design review before build. Review rework rounds on the patch so far: **1** (R1/R2); at most two rework rounds are allowed. Compilation/test-development attempts are not extra independent review rounds. Cross-vendor Fable high review is queued for the 2026-12-20 03:00 ET reset; this parent review does not replace it or constitute PR acceptance.

Do not integrate m5/u2-native to roll back this proposal. If integrated later, m5/edit can revert the R11 merge: R10 D15 is the fallback. Do not silently widen dependency/API/platform scope to overcome a blocker.
