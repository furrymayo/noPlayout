# 0075. Renderer start-up bound

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-29
- **Deciders:** Caleb (D-028, the bound and its 5 s value); franky (what ends start-up, which
  failure a late start is recorded as, where K3a's first-beat clock starts; rework C t_aa650fa5
  of PR #2)
- **Related:** PLAN.md §2.13.1; D-019, D-026, D-028; ADR 0067 (K4 UI-thread probe), ADR 0072,
  ADR 0073

## Context

On the Windows CI runner a renderer's first program-page load is slow: from configure to the
active's first `PageLoaded` took p50 1.22 s, p95 1.77 s, p99 1.95 s (430 starts in the kept
engine logs of 16 PR #2 runs), and CEF keeps the renderer's UI thread busy 450–700 ms inside
that load. Two tests fired on those healthy starts:

- K4's UI-thread latency (> 500 ms), 0.77–1.73 s after configure;
- K3a's first-beat test: the page registers only after `PageLoaded` (the identity is handed
  over in `OnLoadEnd`), so a load past 2 s from configure meant no page and K3a at 2.0–2.1 s.

Across those 16 runs, 47 such K4/K3a hit an active before its first load: 44 on windows, 2 on
macos-arm64, 1 on macos-x64; none on linux. Each one cost a needless recovery, and on
`recovery/static-scene` (the "no false detection" control) it failed 2 of 8 Windows runs
after ADR 0073. The cold restore only restarts the same slow load. Caleb chose (D-028) one
start-up bound of 5 s in place of those two tests until the first load.

## Decision

1. **Start-up** runs from a renderer's configure (`program page configured`) until its first
   `PageLoaded`. If that event is lost, the first supervisor tick at which its page is
   registered on the bus also ends start-up (a registered page has loaded). A promoted standby
   has already loaded; a cold-restored renderer starts again.
2. During start-up the active is not judged by **K4's UI-latency test** or **K3a**. K1 (process
   exit), K2 (`PageTerminated`) and **K4's missed-Pong test** (the ipc thread, not the UI
   thread) apply as before. The supervisor keeps checking the standby's health.
3. **Bound:** an active not loaded **5 s** (`STARTUP_BOUND`) after configure fails. It is
   recorded as **K4** if its UI thread is still blocked (latency > 500 ms), else **K3a**, and
   handled like any other K4/K3a (warm promotion if a standby is ready, else cold; loop guard
   unchanged).
4. **After the first load nothing changes,** with one consequence of moving the start: K3a's
   first-beat allowance (2 s, `BEAT_DEADLINE_LOADING`) is timed from the later of configure (or
   promotion) and the first load, so a page that loads at 4 s has 2 s to register and beat,
   as one that loaded at 0.3 s had before. Beat ages, the 500 ms beat deadline, the 500 ms UI
   limit, the K2g probe and the D-026 grace are unchanged.
5. The standby's own health check (rebuilt when it has not beaten 2 s after configure) is
   unchanged: a slow standby start costs a rebuild, never a recovery on air.

Unit tests in `supervisor.rs`: `a_start_up_hang_past_the_bound_is_still_caught` (UI thread
blocked and never loads → K4 at the first tick past 5 s; never loads with the UI thread free →
K3a there), `a_slow_first_load_is_not_a_failure_inside_the_start_up_bound` (the Windows
static-scene shape) and `after_the_first_load_the_ui_latency_test_applies_at_once`.

### Why 5 s

The largest configure → first `PageLoaded` seen on any lane is 2.03 s (windows; the series is
cut off at 2 s by the old K3a, so the true tail is somewhat longer), 1.80 s on macos-arm64 and
1.47 s on macos-x64. 5 s is about 2.5 times the longest observed and leaves the K3a first-beat
allowance (2 s) after it.

## Consequences

- **On-air cost.** A renderer that hangs during its own start (engine start, cold restore) is
  caught at 5 s instead of 1–2 s (up to 7 s for one that loads at 5 s and never registers). It
  is not on air yet in either case: the output holds the last frame (or black at engine
  start). A cold restore whose new renderer hangs takes up to 5 s longer before the loop guard's
  next attempt. R17's 5 s engine-restart budget cannot be met in that failure case (it could
  not before either: the second attempt waits 2 s of back-off). `TODO(M6)`: re-measure the
  configure → `PageLoaded` time on the air Windows hardware and revisit 5 s.
- Recovery code changed, so D-027's macOS gate applies before merge: an S7a run on the M2 mini
  (Aqua, double-click kit) at the final head, results in the PR. S7a injects only after the
  standby is ready, so detection numbers are expected to be unchanged.
- The `Startup` state is per incarnation (`Renderer::loaded_at`), so a warm promotion never
  re-enters start-up.
