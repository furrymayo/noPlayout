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

## Alternatives rejected

- Fixed greys / the plan's guessed boxes: fail on a real empty monitor or overlap.
- Subtract every graphic that might ever coexist: full-frame matchup leaves no
  scorebug/sponsor region even though all observations happen after it is off.
- Lowering thresholds, altering graphic fixtures or `--no-pixels` as evidence:
  would mask a bad oracle or stop checking the real rendering path.
- API transport fallback when a key fails: would not prove keyboard operation.
- New image/WebSocket libraries: unnecessary; standard library and macOS sips suffice.
