# noPlayout's additive controlled folder picker (D16)

Status: proposed (accepted when Caleb approves the PR). Independent patch/unsafe review is still required; capability approval is not that review. Patch review rework rounds so far: **0**.

## Provenance and reason

- Upstream: [PolyMeilex/rfd](https://github.com/PolyMeilex/rfd), crates.io rfd **0.17.2**, MIT (see unchanged LICENSE).
- Published crate SHA-256: `20dafead71c16a34e1ff357ddefc8afc11e7d51d6d2b9fbd07eaa48e3e540220`.
- Pristine import: `5af0da16110c13f9234e1a09dee0c45d1c7b50f6`. Its full tree was byte-identical (`diff -r`) to the installed registry source; the cached crate archive matched that SHA-256. All published source, manifest, lockfile, examples and licence files were retained.
- Authority/contract: [ADR 0159 D16](../../docs/adr/0159-save-is-publication.md), [ADR 0188](../../docs/adr/0188-vendored-rfd-controlled-folder-picker.md), and [ADR 0146](../../docs/adr/0146-editor-api-and-publication.md).

Stock rfd erases Windows picker failures into Cancel and exposes neither a sheet-only fail-closed constructor nor a dismiss handle. D16 adds only that controlled-folder path, preserving upstream APIs/behavior. Linux backends are not patched and Linux native folder export remains disabled. D15's no open-picker deadline, single-flight, atomic staged publication, bounded I/O and bounded Reveal are unchanged.

The root keeps its exact `=0.17.2` dependency and selects this path via `[patch.crates-io]`. Root Cargo.lock changes only by removal of rfd's source/checksum lines. This crate stays outside workspace members. Its own already-published futures dev-dependency and unchanged Cargo.lock supply the standalone tests; no test crate/version is added to the application graph.

## Reproducible delta

`noplayout-patches/0001-controlled-folder-picker.patch` is generated from the pristine-import commit to the implementation head, excluding this README and the patch directory. The final source delta is **732 added / 8 replaced lines across 10 files** (the replaced lines are exclusively crate-private visibility). It adds **20 unsafe blocks** and one unsafe Win32 callback declaration. Counts include tests and safety comments, not the README or generated patch.

- `Cargo.toml`: +1 line, only `Win32_System_Threading` on the existing locked windows-sys 0.61 dependency. No crate added; published lockfile unchanged.
- `src/lib.rs`: +3 lines, platform-gated public controlled module.
- `src/controlled.rs`: +660 lines, new API/state, main-thread sheet constructor/completion, STA worker/closer, pure classifiers and host/real-Windows tests.
- `src/backend.rs`, `src/backend/macos.rs`, `src/backend/macos/file_dialog.rs`, `src/backend/win_cid.rs`, `src/file_dialog.rs`: eight visibility-only replacements (`pub(crate)` modules/builder field).
- `src/backend/win_cid/file_dialog/com.rs`: +20 lines, additive shell-item display-name/path helper retaining its own HRESULT stage.
- `src/backend/win_cid/file_dialog/dialog_ffi.rs`: +40 lines, additive controlled-folder builder/result helpers preserving build/options/folder/title/result/display-name errors.

No existing function body was edited or extracted. The new Windows helpers are necessary because the original set_path helper consumes SHCreateItemFromParsingName failure and the original get_result helper combines shell-item/result/display-name handling. Existing callers still use those original implementations unchanged.

## Unsafe inventory (20 blocks, every block has a SAFETY invariant comment)

New `controlled.rs` macOS constructor/completion (five blocks):
1. NSApp.isRunning: live app accessed with run_on_main's actual main-thread marker.
2. Retain explicit NSView: caller keeps the explicit owner alive through construction; retain before obtaining/retaining its NSWindow, on main.
3. attachedSheet: retained live explicit NSWindow on main.
4. URL/path conversion: actual AppKit main-thread completion; retained panel and returned URL live through conversion.
5. beginSheetModalForWindow: retained explicit owner/panel; AppKit copies the completion and invokes it for that sheet.

New macOS dismissal (two blocks):
6. sheetParent: retained panel on main, no cross-thread AppKit access.
7. endSheet:returnCode:Cancel: retained panel and its actual current sheet parent on main; ends the sheet through the ordinary completion path, never runModal. AppKit SDK `NSWindow.h` sheet API declarations/documentation (begin/end-sheet and sheetParent, lines 578–602 in the inspected SDK) specify the attached-sheet relationship; `endSheet:returnCode:` passes Cancel to completion. Dismiss is queued with DispatchQueue.main and rfd run_on_main, not a synchronous wait on the caller.

New Windows worker/closer (three blocks):
8. GetCurrentThreadId: no pointer parameters, identifies the live dialog worker.
9. Win32 enumeration callback: EnumThreadWindows supplies current top-level HWNDs; only visibility queries and PostMessageW(WM_CLOSE), never a cross-thread COM call or SendMessage.
10. EnumThreadWindows: only the recorded dialog thread; worker joins the closer before exiting, preventing recycled-id targeting.

Additive Windows COM helpers (six blocks):
11. GetDisplayName vtable: owned IShellItem on its creating STA; ABI/output pointer match and successful output is a COM-owned NUL-terminated string.
12. UTF-16 scan/conversion/free: successful allocation remains live until inspected and is freed exactly once with CoTaskMemFree.
13. SetOptions: newly created owned IFileOpenDialog on its initialized STA.
14. SHCreateItemFromParsingName: NUL-terminated UTF-16 input, correct IShellItem IID/output pointer, COM initialized; inspect output only on success.
15. SetFolder: both owned COM objects remain live on their creating STA.
16. GetResult vtable: live IFileDialog on its STA; repr(transparent) IShellItem output ABI, inspect only on success.

Windows-only real test (four blocks):
17. WindowHandle::borrow_raw: live HWND owned by this test through future/dialog-thread completion.
18. DestroyWindow: creation/owner thread, once, after borrowed use.
19. CreateWindowExW: built-in STATIC class, terminated strings and null optional parameters.
20. Owner message pump: only this thread's MSG queue, keeping native owner messages responsive while Show runs.

The enumeration callback's unsafe extern declaration is the Win32 ABI contract for block 9, not an additional unsafe block. No new unsafe impl is added. Six AppKit calls need unsafe with the published objc2 bindings but are safe with the newer workspace bindings; only the two new macOS functions carry a documented unused_unsafe allow for that compatibility difference.

Completion atomically captures the dismiss flag while marking done; it cannot accept a request between result classification and completion. Windows closes at 50 ms intervals for at most two seconds or until done; its worker owns COM, calls Show with the explicit HWND and never substitutes an owner. An early dismissal skips Show. Sender loss is ThreadLost, not Cancel.

## Tests and compiler guard

On a shared host, run every build/test/lint behind the required quiet-window gate. Commands below select this excluded crate's own published dev-dependency lock:

```sh
cargo test --locked --manifest-path third_party/rfd-0.17.2/Cargo.toml -p rfd
cargo check --locked --manifest-path third_party/rfd-0.17.2/Cargo.toml -p rfd --tests --target x86_64-pc-windows-msvc
cargo clippy -p rfd --target x86_64-pc-windows-msvc -- -D warnings
```

Host unit tests exercise synchronous NoParent, every branch of both real-path pure classifiers, idempotent/after-done dismissal and lost sender. The app separately tests real PickOutcome/PickError mapping, close/exit, late registration and permit retention; mounted JS tests cover Windows enabled/Linux disabled and named failure/dismissal states. A temporary app compile probe demonstrated exactly fourteen disallowed_methods errors, one per banned sync/uncontrolled-async API; the probe is not shipped.

A non-ignored `#[cfg(windows)]` test creates a real owner with CreateWindowExW, starts the controlled picker, pumps owner messages, dismisses after 500 ms, requires Dismissed within ten seconds and checks/joins the finished dialog thread. CI explicitly runs this vendor test command in PR #29's Windows/macOS lanes after integration. The actual Windows GUI and actual AppKit sheet/dismissal are not exercised on the Mac host; K's M2 and Caleb's Windows bench checks remain required. Typed-result/classifier tests are not native GUI qualification.

Additional standalone Clippy checks select `--lib --tests` (not the unchanged upstream example programs). Known unmodified upstream diagnostics are retained, not source-edited away:

- macOS: user_alert.rs has two deprecated CFUserNotificationDisplayAlert uses; panel_ffi.rs has two needless_borrow findings; modal_future.rs has an unnecessary_unwrap. Only the additional standalone invocation uses `-A deprecated -A clippy::needless_borrow -A clippy::unnecessary_unwrap` after `-D warnings`.
- Windows: the original async implementations call their original sync trait methods. Only the additional standalone invocation uses `-A clippy::disallowed_methods` after `-D warnings` for those five stock-backend findings. The app/workspace and prescribed Windows gates retain the fourteen bans without this exception; the negative app probe verifies enforcement.
- Newer workspace AppKit bindings also warn about unnecessary unsafe in unmodified upstream code. Those warnings remain visible; no upstream function body is rewritten or broad allow added to application lints.

## Following an upstream upgrade

1. Check the version/archive checksum/licence, import the full new release unchanged in its own commit, and record that pristine SHA. Preserve the exact application pin until the deliberate upgrade review.
2. Before changing behavior, try `git apply --check` with this patch, then apply it to the new imported paths (adjust the version prefix explicitly). Review every helper/visibility hunk against upstream; do not silently enlarge the patch or add a crate/event sink.
3. Repeat host classifiers/NoParent/dismiss/lost-sender tests, real typed app lifecycle tests, fourteen compiler-negative probes, macOS/Windows Clippy lanes, real Windows owner-window CI test, full web/app/workspace gates, deny and licence gates, and the native K/bench checks.
4. Regenerate the patch from the new pristine commit to the reviewed implementation head, excluding NOPLAYOUT-PATCH.md and noplayout-patches. Recompute LOC/unsafe inventory, inspect dependency/lock deltas, and record independent review rounds. A clean textual apply alone is not approval.

## Switch triggers and rollback

Switch triggers to option 2 (native platform adapter), recorded by Rayleigh:
- (a) any app hang/freeze attributable to the picker, in the M2 kit, on the bench or in the field;
- (b) more than 2 review rework rounds on the patch itself;
- (c) an rfd upgrade the patch can't follow cleanly.

If a trigger fires, the adapter needs its own unsafe/platform design review before build. Review rounds on the patch so far: **0**. Test/compile development iterations do not count as independent review rework rounds.

Rollback: do not integrate m5/u2-native. After integration, m5/edit can revert its R11 merge; integrated R10 D15 behavior is the fallback. Do not quietly fall back to an uncontrolled picker, sync/modal path or a new adapter.
