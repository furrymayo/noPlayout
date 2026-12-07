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

One-time keyboard permission: allow Terminal in System Settings → Privacy &
Security → Accessibility. For checkpoint window PNGs, also allow Terminal in
Screen Recording. The kit reports refused System Events calls rather than
substituting an API take. Leave the keyboard and mouse alone while it runs.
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
A mismatch refuses the run before any show step.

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
If nothing remains, print `pixels: n/a (<graphic> covered by <graphic>)` and keep
that graphic's API assertion. An absent full-frame matchup is API-only; when on
it would also get its own drawn check. No scheduled checkpoint has it on air.
No such covered cases occurred in the two retained development runs.

A region is transparent at ≥95% of pixels within ±12 per RGB component of that
run's baseline at the same position; drawn at <60%. The gap between the thresholds
is failure, not indeterminate success. No fixed-grey model or plan's guessed
rectangles is used. Main checks sponsor/scorebug/lower-third/ticker drawn or absent
from exact air; Video Board checks timeout absent at every scheduled checkpoint.
Additional settled presence samples at steps 10, 22 and 26 prove lower-third,
ticker and timeout drawn before they leave.

C3 also requires ≥50% of the measured homeColor rectangle within ±35 of #b3202a,
then <20% matching that original color after changing homeColor to #1f4fa3, then
restores #b3202a and reasserts ≥50%. These two PATCHes are oracle instrumentation
outside the 30 operator steps in both modes, not keyboard-proof substitutes:
the unchanged graphic's schema hides homeColor from the data panel.
C4 compares the settled item-11 sample with item 12, in the current lower-third
exclusive region; >10% of pixels must differ by >20 in at least one RGB component.

Every checkpoint requires both channels' NDI senders to be `sending` when a
runtime is found. Finder runs also require the runtime to be found; no silent
monitor-only pass on the mini. `--no-pixels` is an explicitly labelled diagnostic
escape hatch, never acceptable M4 evidence. Development functional runs without
NDI are labelled monitor-only and do not complete M4.

## Results, local checks and limits

Results are under `results/host-<UTC>-show-keys/` and `…-show-api/`; `host` is a
literal privacy label, not the real machine name. Eight checkpoint lines precede
PASS/FAIL, and the Finder wrapper's last line is DONE with the real exit status.
It retains redacted app/engine logs (`--keep-logs`, S7A_KEEP_LOGS=1), JPEGs, state
snapshots and fractions. The keyboard run additionally crops `screencapture -x`
PNGs to the app window and samples the owned app/engine process tree's RSS and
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
