# 0167. M5 timeline patch and strict absolute/differential pixel judges

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package K)
- **Related:** ADRs 0144, 0148; D-036; PLAN §7 M5 F1–F7

## Context

NDI metadata cannot identify the rendered animation time. The lossless preview/program bar
is distinct from loss through the NDI codec. Existing M2 judges must remain unchanged.

## Decision

Add `noplayout_oracle::m5` without changing old judges. A test-only observer encodes a fixed
512×32 patch at the top left, outside fixture content. Its 256 bits occupy 64×4 cells of
8×8 pixels; LSB-first bytes are magic M5T1, fixture u8, segment u8, revision u32LE, action
u32LE, timeline microseconds u64LE, six reserved zero bytes, CRC32/IEEE over the first28bytes.
The decoder samples the central4×4 RGB of each cell, rejecting ambiguous cells and bad
magic/version/reserved/checksum. This cell discrimination is NOT the content pixel tolerance.
R must draw the patch from its one sampled evaluation time; K cannot infer time from receipt.

Pixel input is bounded tightly-packed full-raster premultiplied BGRA. Explicit normalization
converts straight RGB and replaces alpha from a separate KEY only after exact geometry and
timecode pairing. Missing KEY fails. Every compared component, including alpha/edges, has the
same literal ±2 LSB limit; no mismatch fraction, blur, erosion or arbitrary exclusion mask.
Only the fixed patch region is omitted. Empty/truncated/oversized/different rasters fail.

Judge reports both absolute editor-vs-received and differential plain-reference-sender-vs-
received at identical decoded sample identity. Editor seek must equal actual decoded time;
the named target and actual/distance remain reported. Distance×rateNum ≤1,000,000×rateDen
is exactly one nominal rational frame. Wrong revision/action/fixture/segment fails identity.
No combined NDI verdict is selected: that remains Caleb's root-card decision. Lossless uses
the absolute comparison, unconditionally. Differential does not pardon lossless failure.

## Verification and limits

Synthetic controls cover literal2-vs3LSB, alpha, corruption, old revision/action/fixture,
frozen time, rational-frame boundary, empty/truncated geometry and missing/mispaired KEY.
A sample with codec offset5 fails absolute while matching reference offset4 differentially.
These are logic tests, not CEF/NDI hardware evidence. Raw captures, PNG/delta materialization
and reference sender/receiver orchestration must preserve each frame's source identities.

[ADR 0184](0184-m5-program-identity-binding.md) specifies the test-only program/editor identity
seam and real-receipt registry binding.
No old thresholds or content tolerances are changed.

## R10/R11 amendment: separate editor action receipt (still proposed)

The received/program patch must match expected fixture, segment, revision and program
action. The plain-reference-sender patch must equal the full decoded received patch.
The editor renderer itself paints its identity from its one Evaluation; K must not stamp
the captured PNG. Editor fixture/segment/revision/time must equal the received patch, but
editor action must equal the separate `expected_editor_action: u32` argument to `judge`,
not the program action. Argument order is editor, received, optional plain reference,
expected Patch, expected editor action, target microseconds, rate numerator, denominator.
The offline `m5-judge` sample JSON requires `expectedEditorAction`; there is no program-
action fallback. K obtains this value from `m5IdentityAction` in the actual private
capture response, never by counting/inference. Ordinary builds omit that receipt field.

The editor action is the last successfully applied private Host Action.seq, normally the
load sequence. Seek/Resume and all EditorCommands leave it unchanged: there is no editor
restore frontier. See ADR 0184 for the revision source and acknowledgement rule.
The editor must still be sought to the ACTUAL decoded time; the one-nominal-frame target
distance inequality and literal +/-2 LSB full-content comparison are unchanged. Only the
fixed patch rectangle remains excluded from pixel comparison. New controls reject wrong
editor fixture/segment/revision/time, wrong editor receipt action (including matching the
program action instead), program mismatch and plain-reference mismatch. Old judges stay
untouched; existing M5 tests supply the new argument without weaker expectations.

## Proposed r13 amendment: identity key domain, natural progression only

The (fixture, revision, segment, time) patch is a key into canonical editor state
only for natural progression from segment entry. Every positive enters with
`play --goto 0` without `--skip`, then follows its declared step/next script.
There is no explicit cut or post-entry data/action not also carried by the editor
capture. Internal clocks remain real-time; skip does not fast-forward them.
Explicit-cut frames are diagnostics, never pass/fail positives. Existing runtime
and evaluator tests continue covering cut behaviour; neither clock changes.

Before capture, fix the targets and source/rate/registry binding. For target T in
segment S, retain the FIRST program frame whose decoded fixture/revision/segment
match and whose decoded time t satisfies T - one nominal frame <= t under the
existing distance inequality. T must not exceed the declared segment duration.
Use the ordered complete frame index, not the last/nearest/best-looking frame;
retain the selection trace and original selected full-raster FILL/KEY. Seek the
editor to ACTUAL decoded t, not T. One sample per target; a failure is retained
and stops the positive run. No replacement sample or changed tolerance/deadline.
F4 targets remain 0, 10, 65 seconds; F6 retains five points in every segment.

Sender receipts declare entryMode natural/explicitCut per sample and retain the
actual request and real dispatch response. The acceptance receiver refuses a
positive with an explicitCut or missing receipt before invoking the pixel judge.
Capture action still comes from that exact PNG receipt's m5IdentityAction.
All fixed exclusion, full-content +/-2 LSB, rational distance, normalization,
independent-reference and physical NDI requirements remain unchanged.

K r12 preflight-03's F4 explicit-cut comparison and its OCR are retained as an
out-of-domain diagnostic, not a product defect or acceptance pass/fail sample.
OCR remains diagnostic-only and is never judge input. Rollback: retain the raw
evidence and withhold qualification; never change a clock to match a cut picture.

## R16 amendment: history-free initial clock state

Franky's r16 ruling (2026-12-15) accepts the r13 natural-only amendment above
as written and adds this structural condition. An identity positive requires
evaluated state to be a function of document revision, applied action, segment
time and data only. Any exported internal clock with base `running: true`
carries the original load-to-entry interval, outside that key. Such a document
is outside the identity-positive domain, even for natural entry. This is not a
product-clock defect or permission to change clock/evaluator behaviour.

Before native preflight or receiver pixel judging, validate the actual ZIP
against its authoring receipt (archive hash, manifest, document hash/identity,
revision and registry entry). Inspect that exported document, not a detached
draft or its pixels. Refuse a base-running internal clock with the named reason
`identity positive refused: base-running internal clock`. Missing/unbound source
evidence never qualifies a positive. The retained r15 F4 export is a mechanical
RED-to-GREEN refusal control against the earlier and new paths respectively.

All identity fixture internal clocks have base `running: false` and one boolean
`running: true` key at `timeMs: 0` in the IN segment, with unchanged initialMs,
direction and display. Author and validate through the real Edit API; refusal
of the boolean track is a STOP, never a reason to bypass that API. Linked/data
clocks are not running internal clocks. The load-armed path remains covered by
R's ADR0144 unit/property tests and load-frontier edge rows, not these identity
positives. Whether on-air clock arming should change is a separate Caleb decision.

Natural-02 is closed as retained diagnostic evidence: its original failed F4
ten-second pair/hash stays intact, and its preselected 65-second frame remains
unjudged. Natural-03 uses fresh exports of all eight fixtures and freezes order
and targets before capture. This amendment changes no judge, readClock,
enterSegment, canonicalState, first-eligible selection, tolerance or deadline.

## R17 amendment: segment-entry acquisition, not first-paint latency

Franky's r17 ruling (2026-12-15) closes natural-03 as retained diagnostic
evidence: its first matching IN patch is at output slot k330, timeUs 36823.
Earlier retained trace rows have no decodable patch. The original trace, raw
missed-frame FILL/KEY, STOP and hashes remain intact, with no pixel verdict.
A one-frame window around zero measures first-paint latency after the action
timestamp, not the M5 editor/program pixel equivalence. It must not tune the
protected renderer timing path (separate timing cards).

For a declared target at timeMs 0 in ANY segment, select the FIRST decodable
natural frame matching fixture, revision, applied action and segment, provided
`0 <= timeUs <= 250000`. This inclusive harness bound cites the existing K2g
250 ms no-paint renderer-healthy definition (E-057, ADR 0068). Declare it in
the harness only; do not import or change a product constant. A first matching
frame at 250001 microseconds, or no matching frame before the next target,
is a STOP. Retain the first-paint offset in the entry receipt as a diagnostic.
Never replace a selected frame with a later or better-looking frame.

Judge the entry frame at its own decoded identity: seek the editor to that
exact timeUs and pass that same time as the entry comparison target to the
UNCHANGED pixel judge. Preserve the original declared zero target separately
in the acquisition receipt. The bound changes acquisition only, not a pixel
threshold, judge inequality, normalization rule, action binding or clock.

All non-entry targets (including 10 s, 65 s and F6 interior points) retain the
existing one-nominal-frame rational window and first-eligible-frame rule.
A miss stops the run; it does not widen the window or permit another sample.
Natural-04 freezes all eight fixtures, order, every target and all twenty F6
points before capture. Reused exports require receipt-hash and unchanged-source
proof; otherwise re-author/export through the real Edit API.

Controls: offline replay of the closed natural-03 trace plus original raw
pair retains the old-rule STOP and must select k330 under this policy, without
calling a pixel judge. Unit controls select 250000 and refuse 250001; interior
boundary controls remain unchanged. No replay is a fresh positive or re-sample.
Rollback is to withhold qualification and retain evidence, not alter timing.

## R18 amendment: interior coverage at actual identity

Franky's r18 ruling (2026-12-15) closes natural-04 as retained diagnostic.
Its seven exact PASS pairs and all original trace/raw hashes remain evidence,
but do not qualify a new series. The F6 IN target750000 miss (next782690 at k482)
measures paint cadence under the old coverage rule, not M5 pixel equivalence.
No protected timing cause is attributed or setting changed by this amendment.

For a NONZERO, NON-END target T, retain the FIRST decodable natural frame
matching fixture, revision, actual applied action and segment with:

- `T - one nominal frame <= actualTimeUs <= T + 250000`;
- `actualTimeUs < next frozen target - one nominal frame`, if there is a next
  target in the same segment (a strict rational comparison, never rounded);
- `actualTimeUs <= declared segment duration`.

The inclusive250000-us upper extension is the same harness-declared K2g
E-057/ADR0068 bound as r17. It is coverage, NOT a judge or timing tolerance.
Entry targets retain r17; an end target T=duration retains its existing r17
one-frame eligibility within duration. Frozen targets strictly increase. A
frame serves only one interior target; r17's entry/interior overlap remains
the sole reuse exception. No matching candidate in the declared span means STOP, never
permission to choose a replacement, change a target or re-sample the series.

All new comparisons render and judge at the frame's OWN decoded identity,
including interior/end frames. The acquisition receipt retains declared T,
actual time, signed offset, comparison time and next target. The pixel judge,
normalization, fixed exclusion, LSB rules, clocks and deadlines do not change.
Legacy r17 predicates remain named/documented controls and the end-target rule;
new live positives use the r18 predicate. No earlier assertion is weakened.

Controls: replay the original natural-04 F6 IN trace and original missed raw
pair offline. The old STOP stays intact; r18 selects k482/time782690 WITHOUT
pixel judging. Unit controls cover T+250000 selected, T+250001 STOP, strict next
lower edge and no shared interior frame. Natural-05 freezes the same eight
fixtures, order, targets and twenty F6 points plus these rules BEFORE capture.
Reused exports require receipt-hash AND unchanged-source proof; otherwise use
fresh real Edit API exports (including after accepted source integration).

Cadence is descriptive only, never a gate. Every F6 phase records observed
distinct paint count, rate and maximum inter-paint gap from matching identity
trace plus actual paint metadata. One separately declared, detached ordinary
non-hook F6 natural run records raw-FILL hash changes per output slot with exact
owned cleanup. Report both methods, spans, null/absent observations and limits;
hash changes are a content proxy, not proof of every paint. Do not attribute
cause or tune anything. Package both Studio records with a separate non-gating,
Caleb-owned physical row; it remains PENDING until his actual M2 run fills it.
See `scripts/m5/CADENCE.md` for the explicit observation/rate/gap definitions.

Rollback: preserve all evidence and withhold qualification/push, not alter the
protected timing path or silently count natural-04 toward natural-05.

## R19 amendment: same-paint KEY binding, not output-slot timing

Franky's r19 ruling (2026-12-15) closes natural-05 as retained diagnostic.
Its two earlier selected pairs and endpoint FILL earn no qualification credit.
Before adopting this rule, the retained same-plane raw observations were hashed:
all 100 repeated FILL paint groups and 112 repeated KEY paint groups were
byte-identical; original sealed hashes were verified before and after. No
capture or pixel judgment was performed by that prerequisite control.

Selection remains driven by the FIRST eligible FILL identity under r17/r18.
Within the SAME owned capture epoch, its KEY must have exactly equal `inc`,
`paintSeq` AND `paintedAt`. Prefer the same slot if observed; otherwise minimize
`abs(key.k-fill.k)`, ties to the earlier KEY slot. Never choose another FILL or
join a different paint. The existing 10-second complete-pair bound is unchanged.
The ordered KEY-index frontier proves when an unseen closer observation cannot
win; otherwise continue waiting within that bound, closing the observed candidate
set at expiry. The chosen nearest observation must itself be complete; never
substitute a farther complete KEY for an incomplete preferred one.

Both original slot/timecode records stay intact. The pairing receipt contains
the shared capture epoch, shared paint metadata, both slots and signed KEY-minus-
FILL slot delta. The acceptance adapter validates that binding before calling
the UNCHANGED normalizer. Its equality-only join arguments use the verified shared
paint stamp in this explicitly paint-domain path, not invented equal output
timecodes. No raw pixel or receipt timestamp is rewritten. Legacy diagnostic
records without a paint receipt retain exact-slot/timecode validation. Pixel
normalization arithmetic, the judge, tolerances and editor seek are unchanged;
the pure normalization unit vector proves identical output bytes. M4/output
timing and the production NDI receiver's timing rules are not changed or judged.

Controls cover same-slot preference, nearest/tie-earlier selection, differing
paintSeq/paintedAt refusal and the original no-match bound. Offline natural-05
replay must pair original FILL4246 with KEY4245, SELECTED_NOT_JUDGED, preserving
the old STOP and hashes. No replay is a new positive or a re-sample.

Natural-06 freezes the same eight/order/targets/twenty F6 points plus all three
acquisition amendments before capture. Reused exports require receipt hashes
AND unchanged product/runtime source proof. Per-phase F6 cadence remains r18.
Per-plane coverage is descriptive, not a gate: count observed slots over the
inclusive union-plane observed slot envelope, explicitly excluding unknown
unobserved leading/trailing slots. Never infer an SDK drop counter from that
ratio. The local NDI wrapper exposes `inner().connection_stats()` and
`video_frames_dropped()`; the lossless raw-observer transport does not own an NDI
receiver, so its SDK counter is null/not applicable, not zero. Actual NDI lanes
must read their own receiver counter where exercised. No cause or collector
tuning is inferred; the raw-write path is unchanged for natural-06.

Rollback: withhold qualification/push and preserve diagnostics; do not change
the product clock, renderer, judge or any deadline to obtain another sample.

## Alternatives considered

NDI metadata, nearest-looking frame selection, a configurable bad-pixel allowance or calling
a synthetic receiver a hardware pass would defeat the acceptance contract and are rejected.
