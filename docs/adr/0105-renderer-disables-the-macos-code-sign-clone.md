# 0105. The renderer disables Chromium's macOS code-sign clone (`MacAppCodeSignClone`)

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** franky (card t_c66da713)
- **Related:** ADR 0001, ADR 0040 (process model), D-022 (unsigned macOS build for first air), the 2026-11-28 build-Mac disk report (row 1; org ops notes, outside the repo)
- **Numbering:** first filed as 0069 in this PR; renumbered to 0105 because main's 0069 is a different ADR (PR #2, M1) and 0080–0104 are in use on the open M2 line (PR #7).

## Context

CEF 156 (Chromium 156.0.8078.100) ships Chrome's `CodeSignCloneManager`
(`chrome/browser/mac/code_sign_clone_manager.{h,mm}` at that tag). It is behind the feature
`MacAppCodeSignClone`, which is enabled by default. At every browser-process launch it APFS-clones
the whole app bundle into `$(getconf DARWIN_USER_TEMP_DIR)../X/<bundle id>.code_sign_clone/code_sign_clone.XXXXXX`.
`$TMPDIR` does not change that location. The clone hard-links the main executable, so a *staged
auto-update* of the bundle on disk can't break the running browser's code signature (crbug.com/338582873).
The clone is deleted by a `--type=code-sign-clone-cleanup` helper process, and only
`~CodeSignCloneManager` launches that helper, during a normal shutdown. A process that is killed
never launches it, so its clone stays behind.

The engine kills renderers by design. The supervisor recycles a hung renderer, fault injection
K1/K2 SIGKILLs them, and test harnesses do the same. On 2026-11-28 the M1 renderer test runs left
389 clones of the 332 MB dev bundle on the build Mac (≈125 GB by `du`). They share blocks with the
source bundle until it is rebuilt, and then every clone becomes real disk use. Reproduced on main:
the self-test's clean shutdown leaves 0 clones, and a SIGKILL of the renderer mid-run leaves 1.

## Options considered

1. **Keep the clone; delete it after a kill.** The harness or supervisor would sweep the clone
   directory. But the directory name is random and doesn't identify its owner, so a sweep can
   delete a clone that another live renderer still uses. Every kill path (and every future one)
   would also have to remember the sweep.
2. **Never kill renderers.** Not possible: recovering from a hung renderer requires a kill (PLAN
   §2.13), and fault injection exists to test exactly that.
3. **Disable the feature in the renderer** (`--disable-features=MacAppCodeSignClone`, merged into
   any `--disable-features` already given). No clone is made, so no exit path can leak one.

## Decision

Option 3. `cef_host.rs` adds `MacAppCodeSignClone` to `--disable-features` in
`on_before_command_line_processing` on macOS. The clone only protects a browser whose bundle gets
replaced by an auto-updater while it runs. The renderer has no auto-updater, and noPlayout's
installs and updates replace the bundle with the engine stopped. Chromium makes the same call for
Chrome for Testing, which compiles the clone out because it doesn't auto-update (crbug.com/379125944).

`noplayout-engine --self-test` gains the check `renderer: no code-sign clone`. On macOS it fails if
a new entry appears in the clone directory while the renderer runs or after it exits. CI runs the
self-test on both macOS lanes.

## Consequences

- No more per-launch bundle copies on macOS, however the renderer ends. Existing leftovers are not
  touched here.
- If a renderer bundle is rebuilt or replaced while a renderer runs, CEF helpers launched after
  that come from the new files, as they did before Chromium added the clone. Keep stopping the engine
  before replacing the bundle (dev: `cargo xtask bundle` with no renderer running).
- The self-test check can false-fail if another, unpatched renderer on the same Mac starts during
  the run (for example a branch without this change). The failure message says so.
- Revisit if noPlayout ever ships an in-place auto-updater for the renderer bundle.
