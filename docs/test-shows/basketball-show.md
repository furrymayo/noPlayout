# Basketball: the M4 30-step acceptance show

Scope: PLAN §7 M4, D-031 and D-041, ADR 0135. Two channels of 1920×1080 at
60000/1001: Main (`1`) and Video Board (`2`). This is a functional playout check,
not a pacing measurement or a substitute for the mini's NDI viewing evidence.
Keep noComms running (D-053).

## Start and controls

Double-click `RUN-SHOW-KEYS.command`, then `RUN-SHOW-API.command`, one at a time,
in the reference mini's logged-in desktop. Both launch this kit's app against a
fresh temporary profile, discover the matching engine through `engine.lock`,
`engine.holder` and its persistent `engine.token`, and create the show through the
API. They never attach to, clear or stop an existing engine. NDI sources are
`NOPLAYOUT Show Main` and `NOPLAYOUT Show Video Board`. Watch both in Studio
Monitor and record visible errors separately. Sender health alone does not prove
receiver pictures or NDI alpha correctness.

Three one-time permissions, all under System Settings → Privacy & Security:
Automation → Terminal → System Events; Accessibility → Terminal; and Screen
Recording → Terminal. Answer the macOS permission prompt on the first System
Events call (30-second allowance; later calls allow 5 seconds). The kit names
Automation refusal, Accessibility refusal and lost focus separately; it never
substitutes an API take. All three permissions are preflighted before launching
the app/show, with one instruction per missing grant. Accessibility requests
its prompt with `AXIsProcessTrustedWithOptions`; use + to add Terminal if absent.
Screen Recording requests access once via `CGRequestScreenCaptureAccess`;
choose Quit & Reopen if macOS offers it, then double-click again. Missing grants
are "not yet allowed", not a refusal while a new prompt is still open.
Leave the keyboard and mouse alone while it runs.
No TAKE, CLEAR LAYER or CLEAR ALL confirmation is expected.

Standard layout, numpad mode OFF, `afterTakeSelectNext=false`. Digits are sent
one key per call. Enter cues a Take ID; Space takes; Right Arrow advances a
graphic step; Esc OUTs; Shift+Esc clears all air. Ctrl+Space remains an approved
alternate but is not used here (macOS may reserve it for input sources).

There are no invented hotkeys for custom actions or CLEAR LAYER. `B(name)` below
means Option+Tab to that button, then Shift+Enter for native button activation.
Bare Enter and Space are reserved by the global Playout listener even on buttons;
Shift+Enter avoids that collision. `F(name,value)` means Option+Tab to the named
field, Command+A, then type one character per call. Payload forms are submitted
with their verb button (`Add`, `Set`) using B. This traversal is checked through
read-only macOS Accessibility focus attributes, never AXPress or mouse clicks.
The real native traversal/Shift+Enter behaviour still requires the mini run;
the non-keystroke dry-run is not proof of keyboard operation.

## Fixture and API notation

The committed strict-v1 show `fixtures/test-shows/basketball.show.json` was exported
from the real API. It has fixed item UUIDs and Take IDs 1, 2, 10, 11, 12, 14, 15.
The runner imports the six unchanged existing package directories beneath
`fixtures/basketball-ograf-package/`: `bball-sponsor-bug`, `bball-matchup`,
`bball-scorebug`, `bball-lower-third` (reused for 11 and 12), `bball-ticker`,
`bball-stat-card` (Video Board timeout). Their graphics, manifests, assets and
library code are copied unchanged; no new graphic dependency is needed. Local
library graphic UUIDs are remapped after import, not the fixed Take IDs or data.
Both the show and the measured calibration pin each imported version hash.
A mismatch refuses the run before any show step. `--check-paths` hashes all six
packages using the engine's domain-separated, sorted-path/length/content SHA-256
algorithm. Import ZIPs contain only non-hidden regular files; `.*` path components
and `__MACOSX` are skipped, so Finder metadata cannot change the imported hash.

All paths below are relative to `/api/v1`; every transport call is POST.
`cue(n)`, `take(n)`, `next(n)`, `out(n)` mean `/takeid/n/cue`, `/takeid/n/take`,
`/takeid/n/next-step`, `/takeid/n/out` with `{}`. `action(n,id,payload)` means
`/takeid/n/action/id` with that JSON payload. `clear(1,1)` means
`/rundown/clear-layer` with `{"channel":"1","layer":1}`. `clearAll` means
`/rundown/clear-all` without a body; `failed` must be empty.

On-air notation `L2=1/0` is layer 2, Take ID 1, zero-based step 0. `M` is Main,
`V` Video Board, `Q` is the channel cue. Every row also requires empty pending
changes and selection equal to its last cue/take; actions, OUT and clears leave
selection unchanged. Tally must agree with on-air occupancy. A custom action
must grow that item's engine journal; its graphic-internal clock/score is not
falsely asserted as a change to the rundown's saved data.

## The 30 steps

| # | Operator keys / keyboard-only action | API calls | Expected engine state after the step | Checkpoint |
|---|---|---|---|---|
| 1 | 1, Enter, Space | cue(1); take(1) | M L2=1/0; V empty; both Q empty; selected 1 | — |
| 2 | 2, Enter, Space | cue(2); take(2) | M L2=1/0 L4=2/0; selected 2; Q empty | — |
| 3 | Right, Esc | next(2); out(2) | Matchup reaches step 1 then leaves; M L2=1/0; V empty; selected 2; Q empty | C1 |
| 4 | 1, 0, Enter, Space | cue(10); take(10) | M L1=10/0 L2=1/0; selected 10; Q empty | — |
| 5 | B(Start clock) | action(10,startClock,{}) | Same air/cue/selection; scorebug journal grows; graphic clock runs | C2 |
| 6 | B(Add points…); Team = Home using h; Tab; F(Points,2); B(Add) | action(10,addPoints,{"team":"home","points":2}) | Same air; scorebug journal grows; graphic Home score increases by 2 | — |
| 7 | B(Stop clock) | action(10,stopClock,{}) | Same air; scorebug journal grows; graphic clock stops | — |
| 8 | B(Set clock…); F(Game clock,7:43); B(Set) | action(10,setClock,{"gameClock":"7:43"}) | Same air; scorebug journal grows; graphic clock 7:43 | C3 |
| 9 | 1, 1, Enter | cue(11) | M L1=10/0 L2=1/0; M Q=11; selected 11; V empty | — |
| 10 | Space | take(11) | M L1=10/0 L2=1/0 L3=11/0; M Q empty; selected 11; keep settled pixel sample | — |
| 11 | 1, 2, Enter | cue(12) | Same air (11 stays); M Q=12; selected 12 | — |
| 12 | Space | take(12) | M L1=10/0 L2=1/0 L3=12/0; 11 replaced; Q empty; selected 12 | C4 |
| 13 | 1, 1, Enter | cue(11) | Same air; M Q=11; selected 11 | — |
| 14 | Space | take(11) | M L1=10/0 L2=1/0 L3=11/0; 12 replaced; Q empty; selected 11 | — |
| 15 | Esc | out(11) | M L1=10/0 L2=1/0; L3 empty; Q empty; selected 11 | — |
| 16 | 1, 2, Enter | cue(12) | Same air; M Q=12 (not taken); selected 12; V empty | C5 |
| 17 | 2, Enter | cue(2) | Same air; M Q=2 replaces cue 12; selected 2 | — |
| 18 | Space | take(2) | M L1=10/0 L2=1/0 L4=2/0; M Q empty; selected 2 | — |
| 19 | Right | next(2) | M L1=10/0 L2=1/0 L4=2/1; selected 2 | — |
| 20 | Esc | out(2) | M L1=10/0 L2=1/0; L4 empty; Q empty; selected 2 | C6 |
| 21 | 1, 4, Enter | cue(14) | Same air; M Q=14; selected 14 | — |
| 22 | Space | take(14) | M L1=10/0 L2=1/0 L5=14/0; Q empty; selected 14; drawn ticker sample | — |
| 23 | B(Next item) | action(14,nextItem,{}) | Same air; ticker journal grows (one-step graphic, not NEXT STEP) | — |
| 24 | Esc | out(14) | M L1=10/0 L2=1/0; L5 empty; Q empty; selected 14 | C7 |
| 25 | 1, 5, Enter (channel follows selection) | cue(15) | M unchanged; V empty, V Q=15; selected 15 | — |
| 26 | Space | take(15) | M unchanged; V L1=15/0; V Q empty; selected 15; drawn timeout sample | — |
| 27 | Esc | out(15) | M unchanged; V empty; both Q empty; selected 15 | — |
| 28 | 1, 0, Enter; B(CLEAR LAYER) | cue(10); clear(1,1) | M L2=1/0; L1 empty; M Q=10; selected 10; V empty | — |
| 29 | Shift+Esc | clearAll | Both channels' air empty; M Q=10 remains (clear does not uncue); selected 10 | — |
| 30 | No key; verify | GET /playout | Both channels' air empty, M Q=10, V Q empty, selected 10, pending empty | C8 |

## Checkpoint oracle

API state is asserted first, polling up to three seconds after the final input.
State snapshots include selected, tally, exact layer/Take ID/step sets, cues and
pending. At kit start the API must confirm all air empty and patterns off.
Baseline capture consumes two consecutive real JPEG frames and keeps the second.
Two empty captures per channel must compare transparent; their full-frame match
fractions are kept in `baseline-test.json`. At checkpoints, one credited stream
discards its initial cached frame and waits for two successive fresh frames that
both satisfy the unchanged pixel rules for the asserted channel state. The
three-second pixel deadline is unchanged; a stable wrong picture never passes.
Channel occupancy/step/identity are rechecked during sampling; only journal-length
changes are irrelevant to this picture-state check. Each `*-frame-sync.json`
records the observations and their match streak (ADR 0139).

`fixtures/test-shows/basketball-regions.json` records measured changed-pixel boxes
in 480×270 coordinates, both matchup steps, both lower thirds, the unchanged
graphic versions/hashes and a measured homeColor sub-rectangle. Diagnostic-only
`bash scripts/show-api.sh --port PORT --data-dir DATA --calibrate --results OUT`
measures each graphic alone and writes proposed calibration to OUT. It is never
an acceptance step and never overwrites committed calibration automatically.

At each checkpoint, for each asserted graphic, the pixel region is its measured
box minus boxes of every OTHER graphic actually on that channel according to the
asserted API snapshot. Erode this exclusive mask by 4 px on outer and occlusion
edges; select its largest exclusive axis-aligned rectangle deterministically.
If nothing remains, print `pixels: n/a (<graphic> covered by <graphic>)`. An
exclusive rectangle below 200 px² is `pixels: n/a (too small)`; retain the graphic
name and reason in the pixel JSON. In both cases keep the API assertion. The
absent full-frame matchup is API-only; step 18 now proves it drawn, and step 19
requires >10% change versus step 18 in its exclusive full-frame-box region.

A region is transparent at ≥95% of pixels within ±12 per RGB component of that
run's baseline at the same position; drawn at <60%. The gap between the thresholds
is failure, not indeterminate success. No fixed-grey model or plan's guessed
rectangles is used. Both channels check sponsor/scorebug/lower-third/ticker and
timeout drawn or transparent from exact air: Video Board checks Main's boxes
transparent, and Main checks timeout transparent wherever not occluded. Extra
presence samples at steps 10, 18, 19, 22, 23 and 26 prove pictures before removal;
step 26 checks Main as well as Video Board for cross-channel timeout leakage.

Before judging, two captures at least 0.5 seconds apart must agree ≥99% in every
asserted region, including the fixed-reference and action sub-regions. A failed
pixel deadline triggers a +5-second diagnostic settled
recapture and writes `recoveredAfter5s: true|false` in the failed pixel result.
Recovery never converts that FAIL to PASS. The failing and diagnostic JPEGs stay.
C1 can fail intermittently if matchup OUT leaves a stale picture; its cause is
being investigated separately, not waived by the kit.

C3 also requires ≥50% of the measured homeColor rectangle (at least 150 px²) within ±35 of #b3202a,
then <20% matching that original color after changing homeColor to #1f4fa3, then
restores #b3202a and reasserts ≥50%. These two PATCHes are oracle instrumentation
outside the 30 operator steps in both modes, not keyboard-proof substitutes:
the unchanged graphic's schema hides homeColor from the data panel.
C4 compares the settled item-11 sample with item 12, in the current lower-third
exclusive region; >10% of pixels must differ by >20 in at least one RGB component.
C3 compares its scorebug pixels with C2, and step 23 compares ticker pixels with
step 22. Each must exceed the committed `actionChanges.minimumExclusive` fraction;
calibration records the actual measured effects and the threshold rule (half the
measured effect, rounded down to 0.1 percentage point). Calibration is diagnostic
and cannot adapt the thresholds during acceptance. Measured scorebug change is
4.4911% (minimum >2.2%); ticker change is 0.8180% (minimum >0.4%). The ticker's
scorebug-excluded presence rectangle contains only its static label, so its
additional action comparison uses the calibrated eroded interior of the topmost
layer-5 ticker. Presence/transparency and cross-channel regions are not relaxed.

The exclusive label region is fixed, but the item text is composited over the
scorebug: both ticker-item references were re-cut from deterministic show samples.
At steps 22/23 the almost empty scorebug strip is not reference coverage.
Each reference is compared with this run's own empty-channel baseline; ≥50%
matching pixels fails with `reference cannot distinguish an empty channel`.

All fixed drawn assertions with usable content also require ≥95% of their pixels
within ±20 per RGB component of committed reference crops in `fixtures/test-shows/`.
This includes C3 scorebug, C4 lower third, matchup steps 18/19, ticker steps 22/23,
sponsor and timeout, plus the other fixed drawn samples. C2's running clock is
not fixed, so it retains presence and change checks rather than a static reference.
The scorebug's C3 digit and clock clusters have additional reference crops: a
clock-only change with addPoints dropped must fail. The ticker's item-text region
also has a reference beyond the exclusive label region. A mismatch prints
`reference mismatch <graphic> at <checkpoint> (<crop key>): <pct>` and remains a FAIL.
At tolerance 20, the reference proves at least about 86 % drawn, not exact opacity.
After the mini's first run or recalibration, measure mini-versus-committed agreement
at tolerance 8. If every crop is ≥99.5%, decide whether to tighten to 8 with an ADR
note. For now, minimum match stays 95% and tolerance stays 20.

For the first mini run, if it fails with `reference mismatch`, follow
`SHOW.md`: run `/bin/bash RUN-SHOW-API.command --recalibrate-references` once in
the kit folder and send Franky that results folder plus the original failure.
This API-only diagnostic runs the same 30 steps and samples but writes only
`reference-candidates` in results, including `match.json` with each crop's match
percent and worst pixel delta (the largest absolute RGB-component difference).
Reference mismatches are recorded, not fatal, in this diagnostic; the empty-channel
reference guard and all other checks still apply. The folder ends in
`-show-api-recalibration` and `session.json` marks `recalibration: true`.
Committed references are never overwritten. It is not acceptance evidence.

Every checkpoint requires both channels' NDI senders to be `sending` when a
runtime is found. Finder runs also require the runtime to be found; no silent
monitor-only pass on the mini. `--no-pixels` is an explicitly labelled diagnostic
escape hatch, never acceptable M4 evidence. Development functional runs without
NDI are labelled monitor-only and do not complete M4.

## Results, local checks and limits

Results are under `results/host-<UTC>-show-keys/` and `…-show-api/`; `host` is a
literal privacy label, not the real machine name. Thirty progress lines and
eight checkpoint lines precede PASS/FAIL. The Finder run budget is 1200 seconds;
timeout prints `FAIL timed out after step N` and preserves the progress log.
The Finder wrapper's last line is DONE with the real exit status; `--check-paths`
does not print DONE. `--no-pixels` ends `PASS (no pixels: not acceptance)`.
It retains redacted app/engine logs (S7A_KEEP_LOGS defaults to 1; set 0 to disable), JPEGs, state
snapshots and fractions. The keyboard run additionally captures `screencapture -x`
PNGs by verified owned window ID and size, with Screen Recording preflight (not
just a non-empty PNG), and samples the owned app/engine process tree's RSS and
CPU at every checkpoint. CPU is `ps`'s lifetime average, not an interval or pacing
measurement. Screenshots require human UI and privacy review before sharing;
selected/tally are engine checks, not a claim of inspecting the webview DOM.
Temporary profiles, credentials and CEF caches never enter results.

Safe checks (no app launch, keyboard control or screenshots):

    bash -n scripts/kit/RUN-SHOW-KEYS.command
    python3 scripts/lib/show-kit.py --dry-run
    python3 scripts/lib/show-driver.py --dry-run
    python3 scripts/lib/monitor-probe.py --self-test
    python3 scripts/tests/test_show_kit.py
    python3 scripts/lib/show-kit.py --check-paths KIT

TODO(M4): STATUS.md holds the two mini evidence rows. Both NDI viewing runs,
actual native keyboard traversal, screenshots and mini resource measurements are
still owed; sibling UI and ADR 0136 must be integrated before staging this kit.
Rollback is to the previous kit folder; profiles are isolated, existing engine
state and noComms are untouched. No product engine/timing code is changed.
