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

## Alternatives considered

NDI metadata, nearest-looking frame selection, a configurable bad-pixel allowance or calling
a synthetic receiver a hardware pass would defeat the acceptance contract and are rejected.
