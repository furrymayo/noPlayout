# 0135. M4 Basketball acceptance kit: one show, state-first measured pixel oracle, two input paths

- Status: proposed (accepted when Caleb approves the PR)
- Date: 2026-12-07
- Deciders: franky, card t_d0d66944, package F; pixel-oracle decisions 1 and 2 of 2026-12-07
- Related: PLAN §7 M4; D-031, D-041, D-053, D-054; ADRs 0115, 0122–0127, 0136 (parallel U0-engine)

## Context

M4's done-when requires the same 30-step Basketball show once from keyboard and
once from API on NDI on the 8 GB M2 mini, at two 1080p59.94 channels. Development
can check the program monitor without the NDI runtime, but cannot certify NDI
reception. The first two attempts correctly stopped: fixed checkerboard greys
were not a valid reference after bilinear downsampling/JPEG, guessed rectangles
intersected other graphics, and global concurrency exclusion subtracted the
full-frame matchup from every useful box. Franky's binding corrections replace
those guesses rather than lowering any threshold.

## Decision

1. `basketball.show.json` is a strict-v1 real API export with fixed Take IDs and
   item UUIDs. Import the six unchanged existing Basketball graphic directories
   through multipart library import, map only local graphic UUIDs, create a show
   and insert its items through the API. Refuse nonempty air, a pending restore,
   wrong channel geometry/rate or an imported hash different from the show or
   calibration. No product engine code, harness parser, timing environment list
   or launch/timing policy changes.
2. The shared Python driver uses curl for HTTP and a bounded standard-library
   WebSocket client for program JPEGs. Both paths execute one state machine and
   the same C1–C8 state/pixel/NDI checks. Assertions poll actual API selection,
   tally, cue, layer/Take ID/step and pending state, not response acceptance or a
   UI's optimistic state. Custom actions additionally advance the engine journal.
   Wait at most three seconds for state after the final input. Keyboard traversal
   itself is separately bounded and may take longer than three seconds.
3. Capture a baseline only after every channel is API-empty with test patterns
   off. Consume two consecutive frames and keep the second; repeat empty capture
   and record its full-frame baseline match fraction (≥95%). Each pixel compares
   to the same baseline coordinate, tolerance ±12 per RGB component. Transparent
   ≥95%; drawn <60%; the middle band fails.
4. Diagnostic `--calibrate` measures each unchanged graphic alone and records
   changed-pixel bounding boxes in 480×270 monitor coordinates, versions/hashes,
   both matchup steps and both lower thirds in committed calibration JSON. It
   does not run inside acceptance or rewrite committed constants automatically.
   Runtime loads those boxes and derives regions per asserted checkpoint state:
   subtract every OTHER graphic on air on that channel, erode the exclusive mask
   4 px, choose its largest exclusive rectangle deterministically. The regions
   file stores boxes, not guessed/global assertion rectangles. Fully covered
   assertions become API-only and the checkpoint prints `pixels: n/a (… covered
   by …)`. The absent full-frame matchup is always API-only; if on at a future
   checkpoint, it also gets its own drawn check. No scheduled checkpoint has it on.
5. Calibration finds the scorebug's homeColor rectangle from real pixels within
   ±35 of #b3202a. C3 checks ≥50% match, changes the live homeColor to #1f4fa3,
   checks <20% match to the original, restores the original and reasserts it.
   These PATCHes are oracle instrumentation outside the 30 input steps, in both
   paths: the unmodified graphic's schema hides this field from the UI. C4 uses
   settled item-11/item-12 frames in the current exclusive lower-third region,
   requiring >10% changed pixels (>20 in any RGB component). Extra presence
   samples at steps 10/22/26 prove lower-third/ticker/timeout before removal.
6. Keyboard operations use System Events, one key per osascript call. They never
   mutate through the API (setup and C3 oracle instrumentation aside). Read-only
   Accessibility attributes identify focused controls; Option+Tab traverses,
   Shift+Enter activates native buttons, avoiding the global Enter/Space transport
   bindings. Payload forms type named fields and activate their verb buttons.
   There are no invented product hotkeys, AXPress or mouse clicks. The actual
   native traversal is not proven until the mini run; dry-run checks never send
   keys. Refusals name Terminal's one-time Accessibility grant. A checkpoint
   window PNG is cropped with `screencapture -x -R`; read-only `ps` samples sum
   RSS and lifetime-average CPU across the owned app/engine trees. Selected/tally
   checks do not claim to inspect the DOM. Human screenshot review remains owed.
7. Both Finder launchers use an isolated settings-driven profile and this kit's
   small `.app` wrapper around the existing app binary. They discover the engine
   lock, holder PID/port and persistent owner-only key (ADR 0136), and require
   matching health identity. They never attach to an existing engine. No token
   value is printed or put in subprocess arguments; the CLI's optional `--token`
   is compatibility-only and `--token-file`/persistent discovery is preferred.
   Both carry keep-logs, record Aqua, require NDI and finish DONE with the real
   result exit code. Temporary profiles/credentials/caches stay outside results;
   kept logs are redacted in memory before copying. Results use literal `host`
   rather than a real machine name. Text scanning does not replace picture privacy
   review. Kit text keeps noComms running (D-053).
8. `xtask kit` copies exact scripts, show, calibration and operator sheet and
   validates every declared static dependency exists and resolves inside the kit
   before archiving. Generated runtime settings/results are not input dependencies.
   Unit tests cover missing/escaping paths and hash refusal, in addition to probe
   overlap/containment/full-cover/disjoint tests and synthetic JPEG controls.

## Verification and consequences

Two real-engine development runs reached C1–C8 green with program pixels, without
NDI. Both repeat-empty baseline fractions were 1.0 on both channels; C3 matched
1.0, negative 0.0, restored 1.0. Covered/API-only region exceptions: none among
the asserted non-matchup graphics. The known absent-matchup API-only policy is
intentional, not an exception. Evidence and exact fractions are retained on the
card's engineering evidence area, never confused with mini acceptance.
One development attempt at C1 had API state remove the matchup while the monitor
frame remained full-screen through the pixel deadline; two unchanged-code runs
immediately after passed. That FAIL and its redacted log are retained. Its root
cause is not established and belongs in integration review, not a relaxed
threshold or an engine change inside package F.

TODO(M4): actual keyboard traversal, screenshots, mini resources, both NDI runs
and human Studio Monitor observations are pending in STATUS. Package F neither
merges sibling UI branches nor certifies their integrated runtime. Rollback is
using the prior kit; no existing show/profile or noComms state is changed.

## R3 review tightening (proposed amendment, 2026-12-07)

This section supersedes the corresponding limits above; the ADR is still proposed.
Caleb via franky required all sixteen Claude-side review findings fixed on this
branch, with strict regressions and fresh real-engine evidence.

- Never retain `engine.token`, even redacted. Read it into the in-memory deny
  list before and after cleanup whether discovery succeeded or not. Bare 32+
  hex runs equal to a deny-list value are token findings; unrelated hashes are not.
- On both channels, assert all non-matchup calibrated boxes with the same
  occlusion exclusion. In particular, Main checks timeout leakage and Video Board
  checks Main's graphics; the step-26 sample also checks Main.
- Add matchup drawn at step 18 and >10% changed at step 19, lower-third presence
  at 10, ticker before/after 23 and timeout presence at 26. The absent matchup
  remains API-only. Exclusive rectangles below 200 px² are explicitly n/a.
- Judge only after two captures at least 0.5 seconds apart agree ≥95% in each
  asserted region; retain both JPEGs and match fractions. At a failed pixel
  deadline keep FAIL and the original image, recapture after 5 seconds, and
  record `recoveredAfter5s` even if the diagnostic picture now passes.
- Recalibration keeps all six graphic boxes unchanged but grows the homeColor
  sample from 54 to 150 px². Measured positive fraction is 0.58. Require ≥50%
  positive/restored and <20% negative as before, with settling on that rectangle.
- Add action image comparisons C2→C3 scorebug and step 22→23 ticker. Diagnostic
  calibration measured 4.4911% and 0.8180% change (>20 RGB tolerance), so committed
  thresholds are >2.2% and >0.4% (half measured effect rounded down to 0.1 point).
  The ticker's largest scorebug-excluded rectangle contains only its static
  label (measured action change 0%). Its action rectangle is therefore the
  calibrated eroded ticker interior: layer 5 is topmost at step 23. This does not
  alter the separate presence/transparent cross-channel oracle or its regions.
- One fixture inventory filters hidden path components and `__MACOSX` from ZIPs
  and reproduces the engine's package hash algorithm for all six path checks.
  No engine hash/filtering code changes. The show template is the only source
  of item data, actions and target mappings; remove the duplicate item table.
- Stream each driver line to Terminal and flushed `log.txt`. Budget 1200 s,
  per-step progress, `FAIL timed out after step N`, curated stage failures and
  Ctrl-C cleanup. The owned app/engine and driver use isolated process sessions.
  Honour `S7A_KEEP_LOGS` (default 1); no DONE for `--check-paths`; no-pixels success
  says `PASS (no pixels: not acceptance)`.
- Distinguish Automation, Accessibility and lost focus. Allow 30 seconds for the
  first permission call and 5 seconds thereafter. Document all three one-time
  permissions including Screen Recording. Screenshot evidence additionally
  requires Screen Recording preflight, matching owned window ID/bounds, window-only
  capture and PNG dimensions. Usopp's native picture review remains pending;
  a non-empty desktop-only PNG is never accepted as window evidence.

Regression tests retain the original reviewer probes' negative controls plus
stream timeout, settle/recovery, exception/interrupt cleanup and screenshot
identity checks. The full native keyboard/NDI gate is still owed; the kit does
not mask the intermittent C1 OUT-picture freeze or change product code.

## F-2 re-review tightening (proposed amendment, 2026-12-07)

Caleb via Rayleigh/franky required M1–M4, F1–F3 and N-a–N-d addressed without
product renderer/engine edits. This supersedes the weaker settle/content checks
in the proposed sections above.

- Require ≥99% agreement per asserted, action and reference region before
  judging. Retain presence/transparency rules and action deltas unchanged.
- Commit lossless PNG crops of the calibration's real decoded JPEG samples for
  every fixed drawn assertion. Require ≥95% pixels within ±20 RGB. C2's running
  clock is excluded from static references. C3 additionally binds separate
  home-score and clock clusters; ticker binds its item-text region as well as
  the exclusive label. A frozen fade/blend or dropped score action must fail.
- Add API-only `--recalibrate-references`: run the same show/samples once and
  write crops only to results/reference-candidates. Never rewrite committed
  references or call this acceptance. If the first mini run fails only on
  reference mismatches, request one diagnostic run and send its folder to Franky
  for the cross-host decision. No automatic threshold/reference adjustment.
- Bind CoreGraphics preflight explicitly in JXA and cast its CF window list to
  an object before unwrapping. Return distinct permission/window/error outcomes;
  only a missing permission gets Screen Recording instructions. A missing owned
  window stays a window failure, regardless of permission; success requires both.
  Test the real JXA with PID 1 on macOS and require a window outcome.
- Preflight Automation, Accessibility and Screen Recording before the keys app
  launches. Check all grants and report one instruction per missing grant.
  Request Screen Recording access once when absent so Terminal can be listed.
  Do not send keys during preflight. Match AppleScript error codes with delimiters.
- Route SIGHUP/SIGTERM through the existing KeyboardInterrupt cleanup and restore
  prior handlers on exit. Test both signals against a real kit/driver subprocess.
- Guard checkpoint/presence wiring with mocked-capture negative controls; mutate
  each of the five reviewed hunks independently and require its regression red.
  Area minima come from calibration; fixture inventory errors are curated; the
  redundant bare-hex scan is removed without weakening literal denial.

## F-3 follow-ups before the mini (proposed amendment, 2026-12-07)

Caleb via Rayleigh/franky required the review's F-1/F-3/F-4/F-5 and N-1–N-4;
F-2 is documentation only pending the first mini measurement.

- Re-cut both ticker-item PNGs from the deterministic show's decoded samples
  (ticker over scorebug), rather than ticker-only calibration. Assert 100% locally.
  Drop the two almost empty step-22/23 scorebug reference strips. Keep their
  existing presence check; do not count those strips as reference coverage.
- Compare every remaining reference with this run's own empty-channel baseline
  at reference tolerance 20; a match ≥50% fails as unable to distinguish empty
  air, including in recalibration. Keep minimum match 95% and tolerance 20.
  These references prove at least about 86% drawn, not exact opacity. Measure
  mini-versus-committed agreement at tolerance 8 after the first run; a change
  requires ≥99.5% per crop and a later ADR note, not an automatic adjustment.
- Diagnostic recalibration computes every reference comparison without failing
  on content mismatch, keeping all other checks. Write per-crop match percent,
  worst pixel delta (maximum absolute RGB-component difference), baseline match
  percent and threshold verdict in `reference-candidates/match.json` beside the
  crops. Mark session `recalibration: true`, mode `api-recalibration`, folder
  suffix `-show-api-recalibration`. Tell the operator to cd into the kit first
  and recalibrate when the first run fails with `reference mismatch`.
- Prompt for Accessibility using `AXIsProcessTrustedWithOptions` with
  `AXTrustedCheckOptionPrompt: true`. Missing permission messages say not yet
  allowed; Accessibility explains adding Terminal with +, Screen Recording
  explains Quit & Reopen. Keep these strings together in the kit wording spot.
- On SIGHUP redirect stdout/stderr to `/dev/null` before raising the interrupt.
  Ignore further HUP/TERM during cleanup, so neither a dead tty nor a second
  signal can bypass child shutdown. Preserve interrupted progress in `log.txt`.
- Reference mismatch text includes the exact crop key. Save JXA window/error
  outcomes in checkpoint window JSON even on failure; never copy raw stderr.

## Alternatives rejected

- Fixed greys / the plan's guessed boxes: fail on a real empty monitor or overlap.
- Subtract every graphic that might ever coexist: full-frame matchup leaves no
  scorebug/sponsor region even though all observations happen after it is off.
- Lowering thresholds, altering graphic fixtures or `--no-pixels` as evidence:
  would mask a bad oracle or stop checking the real rendering path.
- API transport fallback when a key fails: would not prove keyboard operation.
- New image/WebSocket libraries: unnecessary; standard library and macOS sips suffice.

## M4-I5 combined observation contract — 2026-12-07

ADR 0139's I5 amendment composes these kit fixes with the integration's fresh-frame
and state-identity guard. Every capture discards the relay cache. Both images in
the half-second/99% settled pair pass the same presence/change rules, followed by
fixed-reference/color checks and a fresh playout-state comparison (journal length
alone may advance). Failure diagnostics never turn a late recovery into a pass.
All synthetic negative controls remain unit evidence, not mini acceptance.
