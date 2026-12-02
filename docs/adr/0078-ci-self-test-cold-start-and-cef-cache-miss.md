# 0078. CI self-test: a bounded cold-start launch before the 10 s Hello check; a CEF cache miss exports into an empty directory

- **Status:** proposed
- **Date:** 2026-11-29
- **Deciders:** franky (proposed); Caleb (approves at merge)
- **Related:** PLAN.md §4.2 (10 s renderer `Hello`), §8.1 (CI lanes and caches); ADR 0077; card t_2f6fec76

## Context

The macos-x64 lane (`macos-15-intel`) failed three times in three runs of a docs-only change (PR #4), in two ways.

1. **`self-test: FAIL renderer: hello — the renderer did not say hello within 10 s`.** Probes on fresh x64 runners
   (12 runs, three variants each) measured the renderer's *first* launch on the machine at 1.3–6.7 s to `Hello`, almost
   all of it inside `CefInitialize` (framework load is under 1.3 s). The second and third launches took 0.4–1.8 s. The
   self-test runs straight after a release build on the same 6-core runner, so the first launch can pass 10 s. The
   EGL / GPU-process exit lines in the failing logs also appear in every passing x64 run (ADR 0077): with
   `--disable-gpu` the first launch still took 2.9–3.8 s. A bare exec of the bundle executables beforehand (pays macOS's
   first-launch assessment) did not remove the cost either (1.4–2.7 s), and neither did disabling `MacAppCodeSignClone`
   (2.9–6.7 s). The cost is Chromium's first initialise on a cold machine, not a fault in the renderer.
2. **`Export CEF (cache miss)`: `failed to open file …/target/cef/156.0.31/cef_macos_x86_64/archive.json`.** The repo's
   Actions caches had reached 10.6 GB against GitHub's 10 GB limit, so caches were evicted independently. That job got a
   rust-cache hit and a CEF cache miss. rust-cache's save deletes the files under `target/` directories it doesn't
   recognise as build profiles but keeps the directories, so `target/cef/<version>/…` came back as empty directories.
   `cef-dll-sys` then found `$CEF_PATH/<version>` present, skipped its download and failed on the missing `archive.json`.
   Reproduced locally with an empty-skeleton `CEF_PATH`: same error. A job that misses both caches passes.

## Options considered

- **Hello.** (a) Raise the self-test's 10 s bound. (b) Retry the renderer launch on failure. (c) Warm up with a bare exec
  of the bundle executables in `xtask bundle`. (d) Launch the renderer twice in the self-test: a cold-start launch with
  its own bound, then the existing checks on a second launch held to 10 s. (e) Mark the lane informational.
- **Export.** (a) `rm -rf target/cef` before `cargo xtask cef` on a CEF cache miss. (b) Make the export step check for
  `archive.json` itself. (c) Stop rust-cache from saving on branch and PR refs as well, which removes most of the cache
  churn that causes the evictions.

## Decision

- **Hello: (d).** `noplayout-engine --self-test` launches the renderer first with `COLD_START_BOUND` = 30 s (checks
  `renderer: cold start`, `renderer: cold-start shutdown`), then runs the existing `renderer: hello` (10 s, PLAN §4.2),
  `renderer: ping + first paint` and `renderer: shutdown` on a fresh launch. A failed cold start fails the self-test and
  skips the rest. The 10 s bound the engine's supervisor uses is unchanged; only the self-test gains the cold launch.
  Each `Hello` check now reports its latency. (a) and (b) weaken the 10 s check itself. (c) was measured and doesn't
  help. (e) is ruled out by the lane rule (a flaky lane gets a fix, not a demotion).
- **Export: (a) and (c).** `rm -rf target/cef` before the export, and rust-cache `save-if: main`. (b) would duplicate the
  `cef-dll-sys` check without fixing the cause.

## Consequences

- The self-test takes one more renderer start (about 1–7 s on CI, under 3 s on the Studio).
- Real faults are still caught. Unit tests in `selftest.rs` prove that a renderer that never says hello fails the
  self-test at the cold-start bound with nothing run after it, and that the warm launch still fails at 10 s. Mutation
  checks: applying the cold bound to the warm launch, or running the warm launch after a failed cold start, each fail a
  test.
- Branch and PR runs restore main's rust-cache but no longer save their own, so a branch that changes `Cargo.lock`
  builds cold until it merges. The CEF caches (about 300 MB per lane) still save on every ref.
- If a cold start on CI ever exceeds 30 s, that is a real regression and should be looked at, not retried.
