# 0169. Fail-closed M5 sandbox kit and cited co-load measurements

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (t_832ef315, package K); Caleb (D-063)
- **Related:** ADRs 0145, 0148, 0166–0168; D-020, D-021, D-053, D-063

## Context

M4/S1 are on air. M5 tooling must not inherit their profile, launcher or environment.
A memory reading from development hardware is not the8GB M2 co-air verdict. A passing
Rust test process with zero selected cases is not proof that recovery was exercised.

## Decision

`cargo xtask kit-m5` is separate from old `kit`. It rebuilds web and checks R's exact
source/output-digest verifier with requirePlayable=true before native builds. It builds
the editor-feature app only after acceptance-mode UI, bundles CEF, retains R's actual
CEF/recovery executables, then packages an explicit source inventory. No implicit
installation. `--dry-run` is read-only inventory inspection and exits nonzero if any
required binary/runtime/script/scenario inventory is missing. A TODO runtime is refused.

Six RUN-M5 launchers invoke only the fixed M5 sandbox, never current-directory fallback.
Installation is only into the separate M5 root named in the package brief, refuses an
existing destination, and rejects symlink escape. Profiles/work/results are created
inside it, with inherited NOPLAYOUT settings stripped. No live directory/token copied.
Inventory records SHA256 of each file and exact source head; archives exclude profiles,
credentials, dotfiles and parent/absolute entries. Tests cover launcher targets and
symlink/parent escape. First failures and each run's unique timestamp+PID directory
are retained. These rails do not certify that yet-missing fixtures/renderer evidence
are ready; incomplete kit/author modes deliberately fail rather than claim KIT READY.

The integrated-head dry run reports source build products, the canonical playable-runtime
verifier, and stage inventory separately. Its default stage is the builder's exact
`m5-<head>` directory, not an unrelated `m5` directory. Declared integration blockers name
the unfinished editor browser/frame/lossless-capture work (ADR 0156); these declarations
are not proof of preview operation. A successful runtime verifier cannot make missing
recovery executables or unfinished authoring pass. The feature-app build restores the
ordinary production web output on both success and failure, before any later packaging
error can leave the workspace accidentally in acceptance mode. Original build errors
remain errors; restoration failure cannot be reported as a successful build.

AUTHOR now orchestrates F1–F7 plus the linked F4 variant in separate fresh M5 profiles,
retaining logs and native picker paths per fixture. Initial settings reuse only the
canonical pure `settings` factory from the inventory-hashed legacy helper, without
importing legacy fixture/startup/profile-discovery code. Only this run's new process
group is eligible for cleanup. No live-profile discovery or document preloading occurs.
Export read-back imports the canonical frozen GDD projection and checks all seven F5
field kinds, defaults and bindings, image paths and sidecar byte identity. These checks
are not receiver/pixel acceptance. A deliberately not-ready scenario manifest and
missing build dependencies refuse packaging before creating a partial stage.

Round6 adds the compiled behaviour scenario and generated picker inputs, retains the
real D15 native ZIP rather than a browser-download observation, and distinguishes
`recordingsIntegrated` from the overall `ready` guard. The latter stays false while
the receiver pipeline is incomplete; only NATIVE may launch the unqualified candidate.
Exact-head software rows are computed from `target/m5-evidence/<head>`: nonempty real
`editor_cef`/`editor_load_cef` runs including playing-nonzero restoration, eight real
API export/schema-reimport receipts with hashed native PNG references, and the actual
pinned F7 smoke/owned-container removal. Missing/stale/empty receipts never pass.
The candidate carries curated authored ZIPs, references and software-row summaries,
never the engines' credential-bearing scratch profiles. Physical rows stay PENDING
with Caleb as owner. Receiver preparation stays PENDING(R/K), because the oracle's
timeline patch encoder has no canonical-runtime call site and ordinary `send-ref`
emits a timing pattern instead of the authored fixture. This is not papered over by
post-painting captured PNGs or by calling a synthetic receipt physical evidence.

Round 5 adds an explicitly unqualified `--candidate` path: it requires real build
products, a clean source worktree and the same complete safe file/hash inventory, but
does not require `scenarios.ready=true`, create an archive or claim acceptance. This
breaks the bootstrap cycle where the physical acceptance launcher could not run until
its own physical qualification had already passed. Only the native-transfer launcher
may use such a candidate; ordinary authoring/recovery/NDI modes retain their existing
ready guard. Installing a candidate requires an explicit `--candidate` flag, and is
still parent-owned after review. K does not install or stage to the M2. Dry run emits
a per-item PASS/FAIL/PENDING table with an owner on every PENDING row; an existing
binary never turns preview, native, receiver or co-load qualification into PASS.

R's exact `cef_designed_protocol` and `designed_recovery` targets are stamped with one
source head. A dedicated recovery-only engine is built with the compile-time test-hook
opt-in, copied to `bin/recovery`, and ordinary engine output is rebuilt without it even
if that copy/build fails. Recovery explicitly selects that separate engine and ordinary
renderer/output paths; it never falls back to the ordinary engine. No detector,
renderer-pump or recovery-threshold source is changed. Studio callers supply the
foreground quiet waiter through `NOPLAYOUT_M5_QUIET_WINDOW`; each new build/runtime
check honours it, and exit75 calls it again rather than bypassing the lease.

`RUN-M5-NATIVE.command` drives ordinary Export/Folder/ZIP/repeat/Reveal controls in a
fresh isolated show. System Events selects/cancels only the owned native sheet, with
a recorded manual fallback. Its six ordered filesystem checkpoints enforce Cancel's
no-fetch/write-phase/no-residue result and unchanged originals on same-name failure.
The actual app records bounded sanitized Health/playout round trips, committed loaded
take sequence and renderer paint counts throughout baseline, sheet and Reveal intervals.
Samples bracket every interval; the declared 1s cadence bound must hold in the baseline
and every operation, with no averaging, counter reset or short-interval substitute.
This is API/renderer-output no-hang evidence, not an independent NDI-pixel pass. First
physical native exercise remains Caleb's M2 run; see `scripts/m5/NATIVE-M2.md`.

`co-load.py` uses Python3.9 stdlib, samples at1Hz, tracks process membership by PID+birth,
records per-process RSS/nice, summed sampled peak RSS, compressor use, swap and pressure.
It never kills/reprioritizes anything and leaves noComms unchanged. The packaged
observer supplies a strict bounded sanitized set of engine/receiver facts; no
credentials/raw Health dump enters these results. Missing observer facts fail, never
become zero counters. Live independent receiver production remains PENDING(K adapter).

The workload is ten minutes baseline, ten visible Edit, ten after leaving Edit, with
2×1080p59.94 and four program/standby renderers, playout previews off, noComms present.
The authoritative fail lines are ADR0145 §Measurement and acceptance (fail paragraph):
editor tree >768MiB twice at1Hz; sustained combined RSS >6144MiB; ANY swap growth or
memory-pressure warning; new on-air recovery, unexpected child restart, existing oracle
failure; editor failure/self-stop also fails co-air usability. Counter reset or changed
head fails, not a new baseline. Soft640MiB remains descriptive, not an invented fail
line. Franky's round-2 D5 defines sustained combined RSS as at least ten consecutive
1Hz samples strictly over6144MiB. A sample at or below the line resets the streak.
Every report prints the sampled peak and total sampled seconds over the line, including
short non-failing excursions; no averaging hides them. D-063 failure prints FAIL and
“Edit not allowed on an on-air machine”; M5 stays open. No extra256MiB swap allowance.

## Proposed r8 amendment: sampled role replacements (2026-12-15, franky ruling)

`childRestarts` starts at zero on the first observer sample of this co-load window.
It is the cumulative number of consecutive-sample intervals containing at least one
of these signals, counted ONCE per interval even if several roles/channels change:

- Per channel, change of renderer PID or incarnation, standby PID or incarnation,
  or outputGeneration; increase of promotions+coldRestores; a new supervisor record;
  or launchFailures becoming positive after zero.
- Engine PID or process epoch changes (the API serializes the epoch at Health.epoch).
- Editor handling originally followed the r8 PID-to-null rule. This bullet is
  superseded by the proposed r9 logged-step ruling immediately below.

PID/incarnation/generation changes retain replacement evidence at the next sample
even if a replaced parent itself was missed. Coverage explicitly excludes CEF GPU,
utility and renderer helpers restarting inside a live parent, and a child exiting
before configuration whose relaunch leaves the same observed identity (fresh PIDs
normally prevent the latter). Helpers under every observed renderer parent are
sampled by PID+birth; additions/removals go only to helper-churn.jsonl's helperChurn,
not to OBSERVER or the judge, because utility processes legitimately spawn on demand.
This is sampled detection, not an exhaustive spawn count or privileged OS tracing.

One persistent observer subprocess retains the counter across all three phases.
The driver requests samples at a target1Hz and continues sampling during operator
phase confirmations. Any successful-sample gap over2.5s, failed/timeout/unparseable
Health read or missing required fact is fatal; no retry starts a new zero baseline.
The Health request has a whole-read deadline and256KiB body bound, checks HTTP Date
freshness within2.5s and advancing engine uptime within an epoch. This bounds reads,
not a claim that HTTP Date timestamps every internally cached publisher field.

Existing Health facts bind all channels' geometry/rate with agreement checks,
effective playout-preview policy, current renderer/standby roots and editor state.
recoveries means promotions+coldRestores (attempts, not completed-only restores).
The live engine PID's kernel executable path must be the kit's engine under its
root, with SHA256 equal to inventory.json; identity is then the kit VERSION SHA.
The token is read only from the selected isolated work/profiles directory and sent
in the request header, never argv, stdout, diagnostics or errors. No raw Health or
API error body is copied. Required fields never default to zero/false. The API's
documented serde-omitted editor.pid means None only with a confirmed inactive state
and no extra editor tree under the engine. idle maps to stopped only with that proof;
an idle/live-tree mismatch fails. An omitted standby is corroborated by explicit
supervisor.standbyPid=null. These are schema-defined absences, not unknown defaults.

Independent receiver inputs are bounded receiver/<phase>.json files in the new
result directory. Their envelope carries runId, phase, writtenUnixMs and sources;
each source has source, rateNum, rateDen and its real analyze::Report under report.
source sets must match Health's configured sender names exactly; all source rates
must match the channels, timestamps must be no older than2.5s, and report.pass must
be boolean. Connectivity counts never imply PASS. Fake files exercise this consumer
only; no live producer or fixture receiver is supplied here. The r9 investigation
below makes that wiring STOP(R/K) on the editor identity plane, not a physical
acceptance task for Caleb. Overall ready remains false.

COLOAD invokes the inventory-required observer itself, with no path prompt. It
discovers only a unique live engine under this kit's isolated profiles and verifies
its executable hash. The memory root includes the verified kit app parent when
present, so its UI descendant tree is not omitted by choosing only the engine PID.
A unique nocommsd name match requires operator confirmation; only no/ambiguous
matches prompt for a PID, which is validated again. Neither the
engine nor noComms is killed, reprioritized or configured by this discovery.

### Proposed r9 amendment: logged editor entry and bounded teardown

Franky's2026-12-15 r9 ruling supersedes only the editor bullet above. A measured
null-to-PID transition during the runner's logged enter Edit step increments
editorStarts, informational only. PID-to-null increments editorTeardowns rather
than childRestarts ONLY on the first null sample when the product explicitly
reports idle/stopped, the process table shows no editor tree under the engine,
and the sample lies between the logged leave Edit start and start+5s inclusive.
PID swaps, acquisition outside enter Edit, uncommanded null, and entry into failed
remain replacements. A leave window without confirmed inactive/no-tree completion
within5s exits nonzero with editor-teardown-incomplete. No retry, counter reset,
extra time/count allowance, or other resource/recovery/timing-rule change is made.

The runner flushes a run-bound sequenced runner-steps.jsonl before sending each
step ID. The observer corroborates it instead of trusting a phase label or caller
timestamp. Sampling continues while prompts are open. For teardown, the operator
first confirms readiness without leaving Edit; only then does the runner log the
five-second window and instruct the operator to leave. Completion is observed
before the end event is logged. Start/teardown totals stay in diagnostics, never
in the OBSERVER key set or memory/pacing judge. Missing/inconsistent facts still
fail closed; they are never synthesized into a successful teardown.

### Proposed r9 registry writer and remaining receiver STOP

registry.py reads exact own-export bytes and real API receipts, checks export and
document hashes, receipt/manifest/document IDs and u32 revision ranges, and uses the
known authoring scenario argument for F1=1 through F7=7, F4-linked=8. Segment bytes
come from the authored exported segments array's one-based order, never display
names or guessed UUID prefixes. Missing/duplicate identities, zero/out-of-range
bytes, duplicate segment bytes and incomplete fixture sets are refused. A schema-
driven validator interprets every vocabulary item used by R's frozen registry-v1
schema and refuses unsupported vocabulary; no new dependency is added. The real
authoring loop retains identityRegistryEntry and writes a hash-bound aggregate.
Action range checking is available for the later adapter; no host action is invented.

The four-plane adapter is STOP, not complete: m5.rs judge decodes the editor plane
as well as the received plane, while ADR0184's module injection selects only the
program role. The private editor render branch has no identity painter/binding.
Writing a registry does not close that seam. No capture is stamped after rendering,
no source plane is duplicated as an independent reference, and no judge assertion
or product source is changed here. R must supply or identify the approved private
editor identity path before Studio NDI/software rows can qualify. ready remains false.

### Proposed r10 amendment: recovery registry provenance and R interface STOP

The recovery launcher supplies the exact packaged identity-registry.json under
work/prepared, never a default or a new registry inferred at launch. It requires
inventory hashes for the registry, its writer receipt and R's schema, the receipt's
registry/schema hashes, matching receipt head and kit VERSION, and schema validation.
Missing, altered, stale or symlinked inputs refuse launch with a named registry
failure; the ordinary engine is never a fallback. This changes harness environment
wiring only, not the recovery tests, product startup or identity semantics.

R r10's k-interface.md and report-e6488dd.txt are a STOP, not an implemented API.
Private Host Action.seq exists for load/dispose, but CR1 Seek/Resume commands are a
separate path. No ruling yet chooses their action identity. No new editor action
receipt, expected_editor_action judge argument or ordinary dual-plane negative
invocation was delivered. The adapter and positive/negative/ordinary receiver
controls remain STOP; no command counter, receipt field or pixel plane is invented.

### Proposed r11 amendment: implemented interface, publication STOP fallback

The preceding r9/r10 missing-interface diagnosis is superseded by R r11 fb3b76a.
Option A retains the last successfully applied private Host Action.seq; private
Seek/Resume/Pause commands change evaluation time without advancing that action.
The instrumented same-capture receipt now exposes m5IdentityAction and the offline
judge requires expectedEditorAction separately from the real program action.
No counter or later status read substitutes for the receipt of the judged PNG.

R's k-interface.md and report-fb3b76a.txt report all local gates green but an explicit
publication STOP pending required review. K r11 instructs no adapter construction
when R's report is STOP. This round therefore refreshes the candidate/software
receipts and recovery startup controls without building the adapter. The software
rows remain STOP for that review/qualification hold, not absent editor support.
No receiver PASS or ordinary dual-plane identity-refused run is inferred from R's
native result or source inventory. Those K controls still require a fresh execution.

### Proposed r12 amendment: approved interface and real lossless preflight

R r11 has passed frontier review and its publication hold is lifted. The previous
r11 STOP-report fallback no longer applies. A capture adapter validates the native
PNG hash and strict u32 m5IdentityAction from that exact capture receipt. It never
uses a later status value, program action, commandSeq or an inferred count.

Before claiming any four-plane or NDI qualification, a lossless preflight reads
real output FILL/KEY pairs with identical slot/timecode and full raster. The existing
oracle normalize function restores premultiplied BGRA from the real KEY; the native
straight-RGBA PNG is normalized the same way. The existing m5 judge compares the
editor at actual decoded time and its independent receipt action to the real program
pixels/action. No patch painting, custom masks or comparison/timing limits change.
The declared cut endpoint is the target; decoded time is not substituted as target.
This preflight alone cannot produce an NDI PASS or populate a receiver report.
A failed lossless prerequisite is retained for source diagnosis before extending
the four-plane adapter. No product code is modified to hide a content mismatch.

### R12 exercised STOP: F4 endpoint does not identify clock state

The captured F1 lossless pair passes with zero component error. The F4 pair has
matching registered fixture/revision/segment/time and independent receipt action,
with zero target distance, but the literal content comparison fails. Program
playAction --skip sets explicitCut; Evaluation.timeMs becomes segment.durationMs,
while readClock still uses elapsed time from its clock anchor. The editor's clean
canonical seek advances clocks through the declared timeline instead. Thus the
same fixed timeline identity can represent different clock pixels for a legal cut.
The actual raw pair, PNG, action/capture receipts and failed judge result are retained.
This is a source/state-equivalence STOP for R/parent disposition, not a new timing
or clock-semantics ruling. No comparison threshold, program frame, editor capture
or identity is adjusted. Do not manufacture the other planes or mark NDI PASS.

### Proposed r13 amendment: natural-only qualification supersedes cut STOP

The r12 explicit-cut F4 mismatch above is retained historical evidence, now ruled
out-of-domain diagnostic (not a product defect or acceptance pass/fail sample).
R13's proposed ADR 0167 amendment defines the natural-entry-only identity key,
fixed first-frame target selection and mandatory per-sample entry-mode receipt.
Missing/explicitCut receipts are refused before a positive. Clocks, product
source, thresholds, deadlines and tolerance are unchanged. Receiver rows remain
unqualified until the natural matrix, independent reference/receiver and negative/
ordinary controls really execute. A serial workspace timeout is reported to E,
does not stop adapter development, but withholds push. No KIT READY is inferred.

The first real r13 natural F4 play receives status504 (5000 ms graphic-method
timeout). Designed runtime.ts:70-78,124-125 finishes after the natural 65000 ms
segment; host/runtime.ts:245-257 bounds every invoke at5000 ms. The request and
actual dispatched/result seq2 are retained. This independently blocks a successful
natural sender receipt. No pixel comparison or substitute/re-sample is claimed.
K does not patch product completion semantics or the existing deadline; parent/R
must disposition this new seam gap before the remaining matrix/four-plane proof.

### Proposed r15 amendment: fresh exports and natural lifecycle setup

R68d3e31 and its parent completion fix supersede the historical natural504 STOP.
Long play/jump resolve at entry; long OUT stop resolves at its4000ms cap, after
which the actor removes the graphic (ADR0144 amendment r12). Record an authored
OUT longer than4000ms as truncated by design; never alter a fixture to avoid it.
All prior attempts remain retained, and new exports must embed the rebuilt runtime.

Quiet gating happens before a native session begins, not between its live lease
setup/load steps. The program selector is ready before loading the graphic, so no
new blocking quiet wait is inserted after its real-time clocks start. Metadata
publication alone does not prove a raw plane's buffered write finished: keep the
first selected slot and wait for exact complete FILL/KEY sizes under the existing
10s pairing bound. Never choose a later replacement frame. No source clock,
host/deadline, existing timing/tolerance assertion or comparison rule changes.

r24 amendment (2026-12-16, parent-authorized): `ready=true` means software integration
is complete: the receiver pipeline is built/packaged and all K/R/E exact-head receipt
rows PASS. Ordinary packaging and `inspect(require_ready=True)` require every row in
`evidence.REQUIRED_SOFTWARE_ROWS` to PASS, with no failed row; inspection also binds the
inventory-covered software summary head to VERSION. The retained same-head bootstrap
candidate supplies producer artifact hashes before an ordinary kit exists, without
reuse of earlier-head evidence. This is not physical qualification: native transfer,
NDI, recovery, co-load, cadence and native authoring remain PENDING(Caleb), and the
ready kit executes those checks. The unqualified candidate/NATIVE-only bootstrap is
unchanged; a candidate remains PENDING and produces no archive. `scenarios.ready`
is not changed by this amendment.

## Verification and limits

Synthetic tests cover clean/failing gates, missing phases, counter reset/head change,
PID reuse, memory units and missing OS observations. Real development --dry-run samples
actual host swap/compressor/pressure and prints NOT_YET_EXERCISED, no app/noComms/NDI
measurements synthesized. Full30minute M2 measurement remains mandatory. Sampled RSS
is not a claimed OS-enforced physical-memory quota or a measured kernel high-water mark.

TODO(M5-K): full author registry/native picker, R recovery receipt and independent
receiver capture/reference sender, live co-load receiver producer and all required assets/tests
must be integrated before a complete archive/launcher run; see STATUS.md. No M2 SSH,
staging, release, deployment or CI policy change. Rollback: do not install this separate
kit; retain all existing operator profiles and M4/S1 launchers unchanged.
