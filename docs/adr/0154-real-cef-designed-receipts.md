# 0154. Real-CEF Designed protocol harness and exercised-case receipts

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_832ef315, package R, round 4)
- **Related:** PLAN §2.13.4/6, §4.3, §7 M5 task 2; ADRs 0144, 0149, 0153, 0169

## Context

The kit builds and invokes two specific integration executables. A test executable's successful
exit alone cannot prove any CEF case ran. The earlier worker's unreviewed interval override
was enabled by runtime harness variables alone, including in an ordinary release binary.
It also changed production mounting behavior to work around a CEF failure; that fix is outside
this continuation's authorization and is not retained.

## Decision

1. `cef_designed_protocol` and `designed_recovery` use the real-engine/renderer/output pattern
   from `cef_authority`. CEF cases are ignored by ordinary unit runs, run serially by the kit,
   use isolated data directories, and disable NDI. This is functional protocol evidence, not
   receiver-pixel, outage, reference-M2 or co-load evidence. The fixture wrapper and document
   are embedded in each executable, so the kit needs no builder checkout to find them.
2. The sole engine control added is the periodic checkpoint interval, not a recovery/detection
   deadline. It requires BOTH `NOPLAYOUT_M5_TEST_HOOKS=1` at COMPILE time and runtime harness
   mode. Setting environment variables at launch cannot enable hooks in an ordinary build.
   Requested/deferred/recorded counters and stored-frontier inspection use the same gate and
   are omitted from ordinary serialized views. Existing discard counting is unchanged. Build
   ordinary on-air engines without this opt-in; K must explicitly arrange an instrumented
   recovery engine rather than assume a normal engine accepts the interval setting.
3. The test probe is an import-free JavaScript wrapper, typed by `probe.d.mts`, over the exact
   embedded Designed runtime. Unit and CEF tests use the same wrapper bytes. The original
   three-field document remains byte-identical. A wrapper-owned `probeReject` checkpoint marker
   supplies deterministic restore-500 injection; it is not a new document/data contract.
   Timer-held promises are a CEF-accessible latch surrogate; the existing explicit-latch unit
   assertions remain unchanged. No normal export contains probe actions or markers.
4. The probe's custom element instantiates the factory in `load`, not its constructor. This
   TEST adapter avoids mutating custom-element children during construction without changing
   the production runtime. It must not hide the production defect: a separate ignored case
   loads E's exact, unwrapped `RuntimeArtifact::graphic_module` in real CEF and requires 200.
   At this change that case returns 500. It remains a failing acceptance regression, not an
   expected-failure assertion, skipped success, or permission to change production mounting.
5. A forged-frontier case alters only a stopped, isolated test engine's persisted checkpoint,
   restarts that engine and accepts the ordinary restore offer. Real host refusal drives the
   real engine's automatic resend, with and without an older cut. The harness never manually
   manufactures a replacement Snapshot or weakens authority/refusal validation.
6. When `NOPLAYOUT_DATA_DIR` is set, each executable writes
   `m5-recovery-<target>.json` with `head` and `cases[{name,verdict,detail}]`. HEAD comes ONLY
   from `option_env!("NOPLAYOUT_BUILD_HEAD")`; no runtime git lookup. Missing/invalid stamps
   are null, so K rejects them. The initialization test opens an empty list; only executed
   case bodies append PASS/FAIL, including errors/panics. Initialization is not a case/pass
   receipt. Plain cargo test without the environment override emits no recovery receipt.
   Writes replace the previous file atomically and I/O failures fail the executable. A
   filtered run selecting neither initialization nor a case emits no new receipt and must
   never reuse a prior receipt as evidence; the kit uses a fresh directory and all ignored
   tests. K must stamp both executable builds and run both targets even if the first fails.

## Verification and limits

Normal Rust/web gates and real-CEF cases are separate results. Counter-based replay, K7,
restore-500 fallback, forged-frontier older/load fallback, deferred overlap and checkpoint-state
shape are exercised here. They are NOT the full Designed countdown-clock edge matrix or a
pixel comparison. The separate unwrapped-export case retains the production load failure.

TODO(M5-R): after the production construction fix is reviewed, finish the F4 countdown
before-first-cut warm/cold/second-kill/default-interval matrix, overlap-C-while-A-held CEF variant,
and the full program/replacement/editor received-ts/TimeSync/serverNow/lag/presentation matrix.
The explicit latch and overlapping-C variant remain covered by unchanged unit assertions only.
The M2/NDI second-kill run remains required; no acceptance bar or scope is deferred by this ADR.

### Reviewed E integration continuation

Franky's resume ruling authorizes merging E's `4e9b763`. E's sole generator now constructs the
runtime in `load`, fixing the custom-element error above for both preview and export. The
unwrapped CEF regression now passes. The probe's hand-written element/mounting adapter is
removed: the harness adds only a test factory decorator to the unchanged runtime bytes and
calls `RuntimeArtifact::graphic_module` for the entire generated class. A new RED→GREEN
assertion requires its generated suffix to be byte-identical to production. All prior module
integrity and import-free assertions are retained. No E-owned source was edited by R.

### Countdown continuation

`designed_recovery` adds five real-CEF countdown cases in `cef_designed/clocks.rs`: warm/cold
K1 and second K1 without any cut, warm/cold with the unchanged default checkpoint interval,
and pre-cut K7 across engine runs. The document is an internal-clock derivative of frozen
contract/probe inputs; reviewed Barlow font/notice bytes are embedded and hash-checked. It is
not editor authoring or NDI pixel evidence. The test-only probe forwards the native clock
node's textContent setter and its serverNow results unchanged, recording actual text with the
exact timestamp used by that paint. Rust compares it with an independent original-start-time
countdown reference using exact displayed-unit equality, never a widened tolerance. No
production runtime hook or renderer change is needed; normal exports never include the probe.

The default-interval lanes remove the override entirely. The cold second restore promotes a
checkpointExact copy; the warm second kill promotes the replayedTimed standby rebuilt before
the first cut. A third warm kill promotes its now-checkpointExact replacement, proving both
classes without pretending that a pre-cut copy upgrades in place. Standby eligibility is Exact
before every warm kill and the on-air clock has no timer flag after every restore. The earlier
clock TODO above is fulfilled for functional CEF coverage; the overlapping-C variant and full
three-role protocol/presentation matrix remain open. M2/NDI acceptance remains unexercised.

### Overlapping-C continuation

`cef_designed_protocol` adds the C-while-A-held real-CEF variant in `cef_designed/overlap.rs`.
Actual results commit in order B,C,A; neither B nor C settling permits a cut while A remains
held. The first cut is at n+2 with all three effects once and an empty tail. Two K1 kills feed
that cut to a fresh replacement and promote it, whose next cut proves all counters still one.
Every stored cut is checked against the unresolved-action set reconstructed from actual journal
order; always-on negative vectors reject a cut overtaking A or C. This fulfills the earlier
overlapping-C TODO for functional CEF coverage, without changing host/renderer guards or timing.
The full three-role protocol/presentation matrix and M2/NDI run are still not claimed.

### Specific-cut identity observation

Round 3 closes the n+1 case's older-cut/tail identity gap. Under the existing build-time
M5 opt-in AND harness-mode gate, PageView exposes checkpointFeeds projected from Conn.fed,
the existing LAST-snapshot refusal-validation map. Ordinary builds omit it. This reads the
actual selected frontier/instance/generation; it changes no selection, storage or scheduling.
After the real replacement is Synced through C (n+2), the CEF test requires its fed frontier
to equal the first n+1 cut and its fidelity to be checkpointExact. The second kill must promote
that exact incarnation, whose next cut proves A/B/C once. A later cut containing C now fails
the test instead of passing from equal final counters. The initial strengthened CEF test was
RED because the observation was absent, then GREEN with actual fed=3 and Synced=4.
The stronger incarnation check also exposed the old test's immediate second K1 taking the
existing loop-guard cold path instead of promoting that replacement. The test now waits 20 s
before the second kill and retains the exact-incarnation and unchanged-feed assertions. No
loop-guard threshold or recovery policy is changed; the failed run is retained in the report.

### K receipt handoff

The receipt-only xtask slice reads the source HEAD before building the two exact recovery
executables and sets NOPLAYOUT_BUILD_HEAD on their shared build command; the same validated
40-hex identity names the stage. Build arguments and other kit phases are unchanged. The
recovery runner attempts both executables even after failure/timeout/launch error and reads
both exact receipt filenames, not a glob that one target could satisfy. It retains both raw
receipts and target errors in recoveryReceipts, then fails closed on any execution or receipt
error (including absent, stale, empty, malformed, duplicate or failed cases). It never changes
an executable failure into overall PASS. Unit vectors and actual executable runs are reported
separately. A separately instrumented recovery engine remains an explicit K integration need.

### Three-role observations remain blocked

An unpublished R test-only observer draft reached E's real private editor browser after
program/replacement timestamp and periodic-sync assertions. After rebuilding the matching
renderer bundle, native lossless capture failed with the existing no-paint deadline. The
failed draft/log are retained outside the build tree for E integration; the new test is not
claimed as passed or weakened to suppress the failure. E's pending renderer-driven BeginFrame
capture work is the dependency. Separately, SessionBus currently sends no periodic TimeSync,
and on_up discards Beat diagnostics so SessionInfo has no lag observation. Those E-owned
changes are requested explicitly rather than made by R. No full three-role matrix is claimed.

### Three-role observer continuation

The resumed matrix integrates E's private-session periodic TimeSync and read-only bounded
Beat diagnostics (ADR 0156). It adds an allow-listed observer only to temporary copies of
host HTML; production host JavaScript remains byte-identical, and normal exports include
neither observer nor probe. Unit vectors check omission of registration credentials/arbitrary
payloads, bounded retention and rejection of missing sync or rewritten/backwards timestamps.

The ignored real-CEF case requires original native load/action timestamps in the program
and the specifically promoted replacement, original replay journal timestamps, actual periodic
TimeSync, nondecreasing serverNow and real Beat lag in all three roles. The private editor
launch uses the real monitor hub/relay, as the preview supervisor does: that relay thread also
completes lossless PNG captures. Its latest native Beat must exactly match SessionBus's
read-only counter/RAF/lag/applied fields, with progress across two periodic sends. No invented
sync or diagnostic value may fill an unobserved cell.

The private presentation toggle must change decoded full-raster PNG pixels, leave its
checkpoint state unchanged, and leave the promoted program's state and visibility unchanged.
Capture deadlines, frame gates, program guards, recovery settings and assertions are not
relaxed. The prior blocked draft above remains historical evidence; a pass is established
only by executing the resumed whole case. When the receipt directory is set, a successful
whole run also writes `m5-item7-observations.json` with the allow-listed three-role samples
and the compile-time build stamp. This remains development-host functional evidence, not
M2 co-load, NDI receiver pixels or a first-air qualification.

### CR1: private resume at the current canonical editor seek

Franky's approved CR1 adds `EditorController.resume(): void` and the private editor command
`{kind: 'resume'}`. The runtime validates loaded/not-disposed state and the presence of an
editor seek before mutation. It resumes that seek by anchoring receipt time and enabling
editor playback, without calling `seek(segmentId, 0)`. A repeat while already playing does
not reset the anchor. Segment, seek time, loop, data, presentation and OGraf/checkpoint state
remain unchanged by the operation. Existing `play` still starts at zero; no program method,
public preview/HTTP shape, timing path or recovery threshold changes.

The page validates the existing instance/generation/request target and dispatches under its
unchanged role, instance presence, refusal, after-paint result and close-cancellation rules.
The shared fixture appends one resume command, its correlated no-instance refusal, and a
successful playing-at-nonzero result; all previous entries retain their order and contents.
The authorized narrow Rust mirror appends `CommandKind::Resume` (wire `resume`) and extends
the fixture round-trip/count/correlation assertions. E owns coordinator support and capture
restoration; this additive contract does not enable or qualify the capture route.

Runtime tests cover immediate same-position playing, later advancement, receipt re-anchoring,
repeat resume, loop on/off, unchanged editor data/eye filtering and byte-identical original
checkpoints, plus unloaded/reset/disposed refusal. Page tests cover parser/target/state/role
refusal and an own correlated after-paint result. The runtime artifact is rebuilt from source
by the normal web build, never patched. E must separately prove playing and paused capture
restoration and the PNG's own paint identity before capture acceptance. Revert this additive
contract/implementation and any dependent capture restoration together; keep TimeSync/Beat.

## Rollback

Revert the additive R continuation commit, or rebuild without the compile-time opt-in to
remove all engine test controls/observations. No persisted production data format, dependency,
renderer source, process authority, timing path, pump, guard, lead or detector threshold changes.
