M5 acceptance tooling

Status (D16 round 1 integration, 2026-12-16): software integration and physical
acceptance are separate. Source integration is available; current-head local gates
and CI belong to the integration handoff, not a physical PASS. No new KIT READY
claim: K must rebuild/revalidate exact-head software receipts before a new isolated
kit is authorized. AppKit/M2, Windows bench and other physical rows remain
PENDING(Caleb); independent cross-vendor review remains queued.

The already-staged 86326ef kit and its receipts are immutable during this work.
Its existing NDI/RECOVERY/COLOAD remain usable under their prior authorization;
D16 NATIVE/AUTHOR require K's subsequent exact-head rebuild/restage. This worker
does no M2/SSH check, stage or launch during K6. Older candidate/ready=false prose
below is implementation history; the unchanged current readiness predicate, not
those historical staging descriptions, governs packaging and launch.

R23 producer implementation (software controls, NOT a physical qualification):
  RUN-M5-NDI keeps its runtime-path probe, first-F1 four-plane proof and existing
  receiver gate first. It then freezes F4,F1,F2,F3,F5,F6,F7,F4-linked with the
  unchanged phase/target plans. Each selected program sample must pass lossless
  before independent reference/NDI four-plane judging. The producer retains only
  the union of declared acquisition windows, with the original128-frame spool
  cap and90s transport bound. An absent exact candidate/first KEY refuses; it
  never substitutes another program sample. Dumping engines close and verified
  phase compaction completes before cold editor imports/references begin.
  native_matrix.py freezes F3 image/fit, all seven F5 kinds, and F7 update/custom
  result cases from certified document IDs/assets/actions. Real ctl load/update/
  custom results precede natural entry. F7's pure setField result is independently
  projected through the real editor data API, with its own capture action receipt;
  this is result-state coverage, NOT transient update/action animation coverage.
  Unsupported action/history projections refuse instead of inventing a reference.
  COLOAD starts one packaged m5_coload_transport receiver before measured samples;
  it keeps cumulative decoded facts across phases, uses the unchanged receiver/
  analyze rules and per-plane watchdog, and closes only its own transport child.
  Settled common-plane watermarks, not file-write times, determine freshness.
  The already-running isolated kit app must supply two configured owned sources
  carrying the existing frame-oracle pattern for this cadence/alpha oracle. The
  producer does not configure/start that app or substitute Designed identity
  patches for the frame-oracle pattern. The approved ordinary fixture is packaged
  byte-identically; manual workload preparation is described below. No automatic
  product configuration protocol is added.
  Installed kits use explicit packaged executables, never Cargo/developer targets.
  Source/unit controls do not qualify an unbuilt/unpackaged/current-head lane.
  scenarios.ready and all candidate/ordinary-launch guards remain unchanged.
  ADR0169 still permits only NATIVE on an unqualified candidate; resolving ordinary
  NDI/COLOAD bootstrap is a parent policy decision, not producer permission.

Producer software receipts (r24 readiness amendment; software only):
  Ordinary packaging requires previewCapture(E), apiExports(K), identityRegistry(K),
  thirdPartyF7(K), receiverPreparation(K), coLoadReceiver(K) all PASS, with no FAIL
  row. The one predicate is evidence.require_complete(rows, head). Head is exactly
  40 lowercase hex characters; row heads are optional, but any present must match.
  software_rows returns a head on every row. Ordinary inspection requires an
  inventory-covered work/prepared/software.json with {head, rows}, head == VERSION
  and the same predicate. Missing software fails integration even with review STOP.
  No earlier-head reuse. Candidates still permit absent rows, remain PENDING and
  create no archive; only their approved NATIVE bootstrap may launch.

  The two new canonical JSON receipts are under target/m5-evidence/<head>/:
    receiver-preparation.json and coload-receiver.json
  Both use this contract (paths below are POSIX relative, SHA256 lowercase hex):
    format: "m5-producer-software/1", head: <current head>
    built: {"target/m5-tests/<target>": <sha256>} for ALL THREE targets:
      m5_capture_pair, m5_ndi_transport, m5_coload_transport
    package: {root: "target/kit/m5-<head>-bootstrap-01",
      inventorySha256: <inventory.json sha256>, files: {<path>: <sha256>}}
    files has exactly bin/tests/<target> for all three, plus
      fixtures/frame-oracle/frame-oracle.ograf.json and
      fixtures/frame-oracle/graphic.mjs.
    controls: [{name: <target>, head: <current>, exitCode: 0,
      log: <relative to evidence-head directory>, logSha256: <sha256>,
      executable: "target/kit/m5-<head>-bootstrap-01/bin/tests/<target>",
      executableSha256: <sha256>}]
    lossless: {head: <current>, exitCode: 0,
      log: <relative to evidence-head directory>, logSha256: <sha256>,
      summary: <relative to evidence-head directory>, summarySha256: <sha256>}
  Built, packaged and inventory hashes must agree with actual bytes; both ordinary
  fixture source files must match the packaged bytes. Bootstrap VERSION must equal
  head and be inventory-hashed. All inventory entries must be safe regular files;
  the required artifacts' hashes are checked directly, without importing kit.inspect.
  The retained bootstrap candidate, NOT a final ordinary kit, supplies these hashes:
  collect fresh controls/receipts first, then assemble the same-head ordinary kit.
  receiverPreparation requires capture_pair + ndi unit controls; coLoadReceiver
  requires coload. Additional distinct controls from the three targets are allowed.
  Run each packaged executable directly with libtest's default pretty output, e.g.
    <packaged-executable> --test-threads=1
  Logs must contain one nonempty successful libtest suite: running count, individual
  ok/ignored lines and matching summary counts, exit 0. PASS labels, zero selected
  cases, duplicate targets, failed suites and missing/empty logs refuse.
  Parent writes the lossless summary from a fresh ALL-EIGHT natural preflight as
    {head: <current>, verdict: "PASS", qualification: false,
     results: [<unchanged receiver_adapter.preflight result rows>]}
  Results must cover F1-F7 and F4-linked, each verdict PASS/processExitCode integer 0,
  lossless.identityMatches/timeMatches true, lossless.absolute.passed true,
  failedComponents integer 0 and comparedComponents positive integer. This reads
  existing judge results; it changes no selector, comparison, acquisition or timing.
  All receipt/JSON/log paths are contained regular non-symlink files; logs/JSON
  retain the 4MiB bound. Binary hashes stream in 1MiB blocks, not bounded read().
  Missing receipt => absent row; stale, empty, unsafe or refused receipt => FAIL.
  UNIT parser fixtures test this contract only and never qualify a software kit.
  These receipts do not certify physical NDI/native/recovery/co-load/cadence or
  native authoring: those rows stay PENDING(Caleb), reviewAndStaging STOP(franky).

Co-load ordinary workload (approved existing fixture, NOT Designed acceptance):
  The installed manifest is
    /Users/Shared/noplayout-kit-m5/fixtures/frame-oracle/frame-oracle.ograf.json
  Its adjacent graphic.mjs is the complete module; no fonts, images, downloads
  or other support assets are required by this existing fixture. Both files are
  copied without text conversion and are required/hash-checked by kit inventory.
  Before COLOAD, use existing import/load/play controls in the already-running
  isolated kit app to import that fixture folder and play it on BOTH channels.
  Load alone paints nothing. Do not invoke its freeze fault-injection action.
  Both channels must be1920x1080 at60000/1001, with four program/standby renderers
  and playout previews off, as required by the unchanged measurement contract.
  Manually configure distinct, uniquely owned NDI source bases beginning with
  NOPLAYOUT M5 followed by a space. Separate Fill/Key uses <base> FILL and
  <base> KEY; Fill+Alpha uses <base>. Each channel's actual layout/fill type must
  match its configured Health senders exactly; the receiver adopts no fallback.
  The runner only discovers an already-running isolated kit engine/profile and
  verifies its executable/inventory hash. It does not start/configure the app,
  read a live/default/M4 profile, or borrow another kit's assets. Missing/stale/
  unreadable facts still refuse. The candidate/ordinary-launch guard is unchanged.
  This ordinary A/B/counter/alpha-ramp workload is only the continuous co-load
  diagnostic. It never replaces F1-F7/linked-F4 Designed four-plane comparisons.

Platform scope of new producer controls:
  Windows CI runs ordinary workspace Clippy/all-targets and Cargo tests under
  bash without an explicit Python setup. Portable Rust window/identity/cap
  controls use no external executables. The NEW Python cross-check and raw-spool
  file-writing controls are explicitly Unix-only; no pre-existing test is skipped.
  Non-Unix raw-spool capture refuses as unsupported rather than probing df or
  waiving the disk floor. Mac production retains its20GiB floor and all limits.
  This is not a Windows runtime acceptance claim. The new setup-metadata Python
  tests likewise explicitly cover the canonical POSIX descriptor-based classifier.
  Permanent producer Python regressions use current requests/contracts only,
  never historical Git lookup, fetch or external evidence. Historical RED source
  executions remain separate retained evidence.

Source-only invocations AFTER review, with fresh output directories and the
approved quiet waiter (the worker does not run these live):
  python3 scripts/m5/native_matrix.py --authored <certified-api-output> --seed <document-seed> --hook <recovery-engine> --pair-executable <m5_capture_pair> --output <new-output>
  python3 scripts/m5/ndi_matrix.py --authored <certified-api-output> --seed <document-seed> --hook <recovery-engine> --pair-executable <m5_capture_pair> --ndi-executable <m5_ndi_transport> --judge-executable <m5-judge> --output <new-output>
The second invocation still runs the runtime/F1 front gates first. On Studio the
recorded NDI_RUNTIME_ABSENT_STUDIO is unchanged: no live transport, installation,
runtime selection or search-path change is authorized. The sealed natural09
series stays on its original execution head; never rerun/rejudge/relabel it.

R21 (ADR0186): natural-07 is closed diagnostic evidence, zero qualification
credit; its two later pairs remain unjudged. No repair/resume. Before the first
editor reference of each phase, import the exact certified ZIP through the cold
reference control channel and preserve its actual response. A separate atomic
setup binding verifies ZIP SHA before/after, actual program/reference import
content hash and live imported manifest/document/revision. Missing/wrong setup
is HARNESS_SETUP_STOP before reference capture or any pixel verdict. Natural-08
is a newly frozen series with the same eight/order/targets/twenty F6 points and
r17-r20 policies, never a repaired old attempt.

NDI runtime absence on the Studio is NDI_RUNTIME_ABSENT_STUDIO, with real probe
output; do not install, copy, select or change search paths. The operator order
now starts with RUN-M5-NDI.command: runtime found/searched paths, an actual F1
four-plane front positive, existing receiver-gate oraclePassed, then the all-eight
NDI matrix with per-sample lossless prerequisites. Native/cadence/physical diagnostics follow. Runtime
absence on the operator machine stops the lane. Package the explicit transport
and lossless bridge executables; no operator-side Cargo/target discovery.
The front positive is F1 only and is NOT all-fixture NDI or continuous co-load
qualification. The original full-matrix and candidate/ready guards remain;
matrix execution is still unqualified. No claim that the first-minute live SDK
path has run on the Studio or M2. Candidate inventory/dry run is not acceptance.

R20 storage/lifetime policy (ADR0185): natural-06 is closed infrastructure
diagnostic; its eleven exact comparisons earn no qualification credit and its
fifth F6 IN pair remains unjudged. Never repair/resume it. Natural-07 freezes the
same eight/order/targets/twenty F6 points and r17/r18/r19 rules before capture.
Close each dumping program source after retaining its selected pairs; collect
references from a separate non-dumping owned source. Before the series require
60 GiB free; between fixtures/phases and before every editor reference require
20 GiB, otherwise INFRA_STOP_DISK. JSON receipts use temporary names and atomic
rename. Closed dumps are compacted only after a manifest and full tar/zstd stream
re-hash agree, with byte counts recorded and originals kept on any failure.
Restore a dump into an owned scratch copy with zstd -dc dump.tar.zst | tar -xf -
from its parent directory; never restore/alter a closed original attempt in place.
Docker rows first stat the local OrbStack socket. If absent, record
INFRA_BLOCKED_DOCKER and continue independent non-container rows; never start,
restart or reconfigure Docker/OrbStack. No product/timing/seek/pair/judge/bound
changes, resampling, physical-machine access, staging or readiness announcement.

Round6 software lane (separate from the physical scripted-UI acceptance):
  python3 scripts/m5/api_author.py --output <new-task-scratch-directory>
  python3 scripts/m5/thirdparty.py <authored-output>/F7 <new-smoke-output>
  node --test scripts/m5/test-smoke-proof.mjs

For exact-head dry-run receipts, commit the source, supply the approved foreground
waiter in NOPLAYOUT_M5_QUIET_WINDOW, then run these source-only collection phases:
  python3 scripts/m5/evidence.py native
  python3 scripts/m5/evidence.py api
  python3 scripts/m5/evidence.py smoke
  python3 scripts/m5/evidence.py inspect
Explicit inspect requires complete software rows; native/api/smoke can collect incrementally.
They use create-new logs/directories, refuse a dirty or changed head and write only
under target/m5-evidence/<head> plus fresh private task-scratch engine profiles.
API collection rebuilds the ordinary debug engine/output before exercising them.
The dry run validates these receipts and raw referenced files instead of inferring
a preview/API/third-party pass from the presence of a compiled binary.

The first command uses ordinary isolated production engines, the real Edit API,
native editor-role CEF capture, a real WebSocket frame consumer and a second engine's
vendored-v1 import validator. It never imports a prewritten Designed fixture into
the authoring engine. F1–F7 and linked F4 are created, loaded, saved and exported;
F6 has twenty declared native PNG references. F7 references cover all eight smoke
stages and bind the API capture identities and export hash. Credentials stay only
inside the owned scratch profiles, never in exported receipts.

Reference preparation also includes F4 at 0/10/65 seconds, F3's changed Image field,
and changed values of each F5 field kind. Every reference records the exact data
actually applied. These are clean lossless editor references, not a physical
receiver verdict. The candidate copies only curated exports/references/receipts.

R r11 is reviewed and its publication hold is lifted by r12. The interface is
implemented: a same-capture m5IdentityAction and separate expectedEditorAction.
The acceptance adapter takes that exact receipt, verifies the downloaded PNG hash,
and never substitutes a program action, later status or command count. A lossless
pair preflight uses real output FILL/KEY at matched timecode and the editor capture
at the decoded time, normalized with the existing oracle. It is not a four-plane or
NDI PASS. Full qualification still requires all real fixture/negative/ordinary
controls and an independent reference/receiver lane. No post-capture stamping.
R13 rules K r12 preflight-03's explicit-cut F4 comparison an out-of-domain
diagnostic, not a product defect or acceptance pass/fail sample. Keep all original
frames, receipts and OCR; OCR stays diagnostic-only. Skip does not fast-forward
real-time clocks. The proposed ADR 0167 amendment limits canonical equivalence to
natural entry/progression, without post-entry changes the editor does not carry.
Positives use natural play without --skip. Fix targets before capture and retain
the FIRST identity-matching frame satisfying the applicable acquisition rule,
not the last/nearest/best-looking frame. Seek the editor to actual decoded time.
F4 keeps 0/10/65 seconds and F6 five points per segment. Every positive requires
the real sender receipt declaring natural entry; explicitCut/missing is refused.
One sample per target, retained failure and STOP, no re-sample. No tolerance,
identity, document, reference frame, clock or captured pixel is changed.
Four-plane positives/negative/ordinary qualification still require real execution.
R16 also checks the actual receipt-bound exported document before preflight and
receiver judging: a base-running internal clock is refused by name, because its
load-to-entry history is not in the identity key. Identity fixtures instead arm
paused internal clocks with a boolean running=true IN key at time zero, through
the real Edit API. Initial values/direction/display and product clock behaviour
stay unchanged. Natural-02 is a retained diagnostic, including its failed ten-
second pair and unjudged 65-second frame. Natural-03 uses all fresh exports and
predeclared order/targets. Load-armed clock coverage remains R's unit/property and
load-frontier edge tests, not identity positives (ADR0167 r16 amendment).
R17 closes natural-03 as retained diagnostic, with original trace/raw hashes and
no pixel verdict. Any segment's zero target takes its FIRST decodable matching
fixture/revision/action/segment frame at 0..250000 us inclusive (harness-only K2g
no-paint healthy bound, E-057/ADR0068). Record firstPaintOffsetUs in its entry
receipt; render/judge that frame at its actual decoded time, preserving declared
zero in the acquisition receipt. Interior targets keep the unchanged one-frame
rational window. The same first frame can serve both targets if those windows
overlap; never substitute the following frame. Failed acquisition/pixels STOP,
no re-sample. Natural-04 freezes all eight fixtures and all twenty F6 points.
The offline entryControl replays the closed trace and verifies its first matching
identity against the original full raw pair; SELECTED_NOT_JUDGED is not pixel
qualification. It never captures a replacement or invokes the pixel judge.
R18 closes natural-04 (including its seven exact pairs) as diagnostic, never
qualification credit. Natural-05's nonzero/non-end targets keep the rational
T-one-frame lower edge, extend through T+250000us inclusive, stay strictly below
the next frozen target's lower edge, and never exceed duration. Ends keep r17.
Only entry/interior overlap may reuse a frame. Every comparison uses actual
decoded time, with declared target/actual/offset preserved in a separate receipt.
Old r17 predicate assertions stay intact as legacy/end controls; new positives
use the explicit r18 predicate. No judge, clock, deadline or LSB rule changes.
F6 hook/ordinary cadence and the separate Caleb-owned non-gating kit row follow
CADENCE.md; those numbers neither qualify pixels nor attribute a timing cause.
The historical first natural F4 attempt received a real 504 method timeout after
5000 ms: Designed play completed after its 65000 ms segment, while the host bounds
each method at 5000 ms. See runtime.ts:70-78,124-125 (Designed) and
host/runtime.ts:245-257. That was a separate natural-action STOP, not the r12 cut
diagnostic or E's workspace test timeouts. No method bound or clock was changed;
no natural comparison completed in that attempt. R15 merges R68d3e31: long play/
jump now resolve at entry; long OUT stop resolves at its 4000 ms original-timestamp
cap and the actor then disposes it. Visual OUT is truncated at four seconds by
design; record any such authored OUT rather than authoring around it. Host bounds,
clock/evaluation behaviour and pixel/timing tolerances stay unchanged. Rebuild and
author/export new packages: immutable K13/K14 ZIPs keep the historical runtime.
Fresh natural comparisons and the complete positive/negative lanes remain open.

The readiness guard is not bypassed: missing or stale mandatory software receipts
refuse ordinary packaging/launch. Unqualified candidates retain their narrower
approved NATIVE-only bootstrap; source controls alone never qualify physical rows.

The smoke helper starts only its uniquely named m5k- container, publishes only
loopback, uses --rm plus an in-container timeout, and verifies removal of that exact
container. Other containers are never stopped. The stock host's real online-logo
request is allowed separately; this is online third-party evidence, not offline CI.
Pixel limits, visibility checks and zero console/page-error assertions are unchanged.

R14 runs each heavy stage separately and detached, with its own output and exit
receipt; poll for completion in calls shorter than350 seconds. Never combine
authoring/native/smoke stages under one foreground supervisor timeout. The F7
runner's outer lifetime handles normal failure and catchable TERM/INT/HUP, reaps
its local children, verifies exact name/ID/nonce before container cleanup and
seals the result even when cleanup fails. Repeated termination during cleanup
does not abort it. The local Docker client cannot forward a fallback lifecycle
signal. Inspect errors are not verified absence. SIGKILL/host loss cannot run a
finally block: cleanup then remains unverified, not PASS. Existing bounds stay.
Historical interrupted runs are retained; their stale containers are human-only
cleanup, never targets of a later run. New runs use fresh nonces/ephemeral ports.

The native UI authoring recorder uses the D16 controlled folder picker and the
produced native file, not the obsolete browser-download anchor hook. Each fixture
gets a fresh destination. Its physical run is still required on the M2; neither the
API lane nor a compiled recorder qualifies it.

Run logic gates from the repository:
  python3 -m unittest discover -s scripts/m5 -p 'test_*.py'
  python3 -m unittest discover -s tests/third-party/ograf-server -p test_recipe.py
  cargo test -p noplayout-oracle --test m5 --test m5_d063 --test m5_cli
  node scripts/m5/test-build.mjs
  node --test scripts/m5/test-export.mjs

Use Node24. `runtime-gate.mjs` requires the exact current playable R artifact; a fresh
A0 TODO artifact is intentionally rejected. `cargo xtask kit-m5 --dry-run` reports
source build products, canonical runtime verification and the exact-head stage inventory
separately. Missing recovery executables or incomplete preview/authoring integration
fail even when runtime verification passes; this is not successful assembly. Full
kit-m5 builds available release components, then refuses missing required test targets
or unfinished authoring. Its feature-app phase restores production web output on error
as well as success. No operator installation occurs implicitly.

When a local, unqualified candidate is explicitly needed, use `cargo xtask kit-m5 --candidate`: a clean head,
real products and full safe inventory are mandatory; no archive is created. Dry run
prints PASS/FAIL/PENDING/STOP-with-owner, not an acceptance pass based on inventory. Only
RUN-M5-NATIVE.command can launch this unqualified candidate; the ordinary launchers
keep their ready guard. Franky reviews and stages it, with explicit `install --candidate`
if appropriate; K never runs that command. NATIVE-M2.md has Caleb's six physical steps.
On Studio export NOPLAYOUT_M5_QUIET_WINDOW to the approved foreground waiter before
kit-m5; every nested build/check waits again and exit75 retries the waiter.

`python3 scripts/m5/co-load.py --dry-run --output <new-task-scratch-directory>` reads
actual macOS memory counters, never synthesizes app load. It labels the result
NOT_YET_EXERCISED. Full measurement takes600s per phase and needs a noComms PID
and the packaged observer executable. COLOAD selects it automatically; there is no
operator observer-path prompt. A unique nocommsd name match is confirmed; otherwise
the operator supplies and confirms a validated PID. The observer returns exactly the keys listed in
co-load.py OBSERVER, including actual engine counters, two-channel geometry/rate,
four program/standby renderers, editor state/PID, playout roots, preview-off state,
and independent receiver oracle result. Missing/stale facts must fail. No key/token
may be printed by that adapter. The script does not launch or stop live processes.
Round-2 D5 defines sustained combined RSS as ten consecutive 1Hz samples over6144MiB.
Peak and total sampled seconds over that line are always printed. The editor's two
samples over768MiB and ANY swap-growth fail lines are unchanged.

R8's observer.py is persistent across phases, with target1Hz samples and a hard
2.5s successful-sample gap limit. It validates the live engine executable against
the kit inventory, reads only the selected isolated profile's launch token, bounds
Health reads and never copies tokens/raw Health/error bodies into evidence.
childRestarts counts observed role-replacement intervals per ADR0169, not every OS
spawn. Helpers' PID+birth churn is informational helper-churn.jsonl, not judged.
Operator phase prompts do not suspend sampling or reset the observer.

The r23 independent producer writes this run's receiver/<phase>.json envelope
with runId, phase, actual-frame writtenUnixMs and every exact configured source,
each with source/rateNum/rateDen and the full original oracle report.
Missing, mismatched or stale inputs fail; connectivity is never substituted.
R r11 supplies both identity planes and the capture-bound action receipt. Its review
hold is lifted by r12; only actual independent receiver execution can now qualify
this consumer. The lossless preflight is explicitly labelled, never copied into an
NDI receiver envelope. No source plane is invented or stamped; ready=false remains.

R9 supersedes the editor-only r8 rule: a logged enter Edit step may count an observed
start informationally. Normal teardown is informational only on the first null-PID
sample with explicit idle/stopped, no editor tree, and inside the logged leave Edit
window of five seconds. Missing those conditions is still a replacement; failure to
complete teardown within five seconds exits editor-teardown-incomplete. The runner
logs step events before authorizing them, keeps sampling, and shows readiness prompts
in Terminal rather than hiding them in a log. Diagnostics retain editorStarts and
editorTeardowns without adding judged OBSERVER fields.

The ordinary API authoring run now records identityRegistryEntry from each exact
export's document ID/hash/revision and actual segment IDs/order. registry.py validates
the aggregate m5-identity-registry/1 against R's checked-in schema and rejects missing,
duplicate or out-of-range values. A registry is not receiver qualification.

M2 double-click order, AFTER franky supplies and authorizes a qualified isolated kit:
RECOVERY now supplies the packaged receipt-bound registry, after checking its kit
inventory hash, writer receipt, schema hash and source head. A missing, altered,
stale or symlinked input refuses launch; there is no ordinary-engine fallback.
Startup controls are software evidence only, not full recovery or M2 acceptance.

1. RUN-M5-NDI.command: ordinary launch requires qualified exact-head software packaging and authorization. Producer source/unit controls are not live NDI qualification; real M2 positives and duration remain pending. Do not supply raw files manually.
2. RUN-M5-NATIVE.command: only on K's authorized D16 restage, set up the two packaged test graphics; Cancel, Folder, ZIP, repeat and Reveal are checked. Also close Edit while the actual sheet is open and separately exit while Choosing; confirm dismissal/cleanup and responsiveness without an alert or fetch/write. Allow up to1230s of app time plus manual confirmations. The separate Windows bench must observe a real dialog, test both Cancel and Esc returning idle/no alert, then pick → exists → close Edit while picker open. Windows CI controls do not replace that bench or M2 AppKit qualification.
3. RUN-M5-AUTHOR.command: author the seven fixtures, linked clock and behaviours; complete each native picker. Nine cases each have a330s app bound and30s read-back bound; M2 elapsed time is not yet measured.
4. RUN-M5-RECOVERY.command: only with that qualified follow-up kit, run both recovery targets and retain both receipts. Each target has a600s runner bound; current physical elapsed time is not yet measured.
5. RUN-M5-COLOAD.command: only after receiver wiring is qualified, confirm noComms and follow the entry/leave prompts. Ten minutes baseline, ten minutes Edit and ten minutes after, plus readiness prompts; leave within the logged five-second window.
6. Return each new results directory, including failures and screenshots. Never return work/profiles or token/settings files. THIRDPARTY is the refreshed Studio software lane; no extra M2 Docker run is requested.

These are runner bounds and the configured30-minute co-load schedule, not invented
M2 benchmarks. A new D16 kit is not staged by this integration worker and must not
be run around any guard. Keep the existing staged kit and prior results unchanged.

`m5-judge <capture-directory>` consumes strict sample.json and four relative BGRA8
files (editor, program, NDI, reference) at one decoded timeline identity. Required
manifest fields: width,height,rateNum,rateDen,targetUs,expected Patch,encoding
premultiplied-bgra8,editor,program,ndi,reference. It emits separate lossless/NDI
reports and requires both binding lanes per D-063. External capture integration
must supply genuine lossless paints and same-codec reference receiver pixels.

Third-party source preparation:
  python3 tests/third-party/ograf-server/prepare.py <new-task-scratch-source-directory>
  docker build -f tests/third-party/ograf-server/Dockerfile -t noplayout-m5-ograf:7a5bc88 <source-directory>

Source7a5bc88 and Robin's executed base digest are pinned in ADR0168. Preparation
records archive/lock/licence hashes. Building an image is not an F7 smoke pass.
No container lifecycle or network CI service is started automatically.

`smoke.mjs` takes explicit local server URL, F7 ZIP, expectation receipt and new
output directory. Receipt must identify real-tauri-controls authoring and the exact
export hash, graphicId/data/update/actionId and eight ordered stages. Every stage
has an independent noPlayout PNG path, integer content region [x,y,w,h], expected
visible boolean. Missing receipt/reference fails; do not substitute EBU scoreboard
or a generated document for editor-authored F7. Browser console/page errors fail.

Operator install is ONLY /Users/Shared/noplayout-kit-m5, never M4/S1 or Application
Support. Installation refuses an existing M5 folder, no overwrite or fallback.
All six launchers use that absolute root. Parent stages after review; K does not
access the M2. Run profiles/results are inside this root. No live profile is read.

Remaining blockers
  Actual Tauri New/Library/Coded/transfer proof and physical M2 native picker qualification.
  F1-F7 recordings exist in web/ui/acceptance/scenarios.ts; real authoring is unverified.
  Feature-only --m5-scenario uses a fresh explicit NOPLAYOUT_DATA_DIR sandbox.
  Picker inputs require NOPLAYOUT_M5_INPUTS inside the same allowed scratch/kit boundary.
  D6: no Studio picker probe. First exercise is Caleb's M2 run; the launcher offers a
  plain manual native-picker fallback and retains the path/confirmation in run logs.
  Behaviour authoring and physical capture/delta/reference execution remain unqualified.
  R's targets exist; functional CEF coverage is partial (ADR0154). `cef_designed_protocol`
  runs restore-500 fallback, forged persisted-frontier fallback (older cut and load frontier),
  held A/B/C overlap (C-after-cut AND C-while-A-held/empty-tail variants), checkpoint-state
  shape, AND an unwrapped production-export load test. The C-while-A-held case verifies every
  stored cut's frontier against unresolved actions in actual journal order.
  `designed_recovery` runs counter-based before-first-cut rebuild/K7 plus five real-CEF internal
  countdown cases: warm/cold second kill without cuts, warm/cold default-interval second kill,
  and K7 before the first cut. The clock is an F4-semantics derivative using reviewed font bytes,
  not editor-authored F4/NDI proof. Actual clock text equals the independent reference at the
  timestamp used for its paint, with no added tolerance. Warm default-interval adds a third
  promotion because its pre-cut rebuilt standby does not upgrade in place; this proves both
  replayedTimed and checkpointExact copies. Fixture validation stays in the ordinary suite.
  R delivered the full three-role protocol/presentation matrix with CR1 receipts; those
  prior-head development receipts do not qualify this candidate on the M2. E's shared fix makes the
  unwrapped production export load successfully on real CEF. The probe now uses E's exact
  generated class with only a test factory decorator; it has no separate mounting adapter.
  Recovery mode selects each target's ignored cases plus empty-receipt initialization. Every
  executed case writes PASS/FAIL to `$NOPLAYOUT_DATA_DIR/m5-recovery-<target>.json`; initialization
  writes an empty list, never a case pass. HEAD is compile-time `NOPLAYOUT_BUILD_HEAD`.
  xtask now stamps BOTH recovery executables with `NOPLAYOUT_BUILD_HEAD` from the same source
  head used for the kit stage. Recovery mode runs/collects BOTH targets even after a nonzero
  exit, timeout or launch error, retains each exact target's receipt/errors in the report,
  and fails the aggregate on any error, missing/stale/empty/malformed/failed receipt.
  The builder now supplies a separate recovery engine built with `NOPLAYOUT_M5_TEST_HOOKS=1`,
  never the ordinary on-air engine. Runtime variables alone cannot enable these hooks.
  `NOPLAYOUT_BIN`/`NOPLAYOUT_HOST_DIR` locate kit binaries/pages; probe inputs are embedded.
  Item 11 (M2 kill/rebuild/second kill with NDI evidence) is not yet exercised.
  Persistent receiver source/unit controls exist; live co-load qualification remains open.
  E preview/capture restoration is qualified only by the exact-head native-suite row,
  not by the candidate inventory. F4 linked selectors and unit are wired.
  AUTHOR includes isolated F1-F7/linked-F4 plus the seven behaviour cases and native
  ZIP read-back. Physical execution is pending Caleb; ordinary packaging/launch
  still requires all mandatory exact-head software receipts and authorization.
  M2 Aqua/noComms run, four CI lanes and Usopp visual review.

ADRs0166-0169 describe evidence classes and the fail-closed boundaries. Never label
an incomplete/dependency-blocked run passed, and never discard an earlier failure.

R19 capture pairing (ADR0167): first eligible FILL still drives selection. In the
same owned capture epoch, KEY must match inc/paintSeq/paintedAt exactly. Prefer
same slot, otherwise nearest slot with ties earlier, within the unchanged10s
complete-pair bound. Keep original slots/timecodes and signed delta in the
receipt. The adapter normalizes a verified paint-domain join without rewriting
either output timestamp or changing normalization arithmetic/judge/tolerances.
Legacy records keep their exact-slot/timecode check. Closed natural05 replay
is SELECTED_NOT_JUDGED and earns no qualification. Natural06 freezes all rules
before capture; no collector tuning or re-sampling inside the series.

Each source also writes receiver-coverage.json after owned cleanup. Its observed
slot counts use an explicitly bounded union-plane observed envelope; unknown
leading/trailing loss is not estimated. gate=false, no cause inference. Raw
observer captures have no NDI receiver counter (null, not zero); actual NDI
receivers can read inner().connection_stats().video_frames_dropped(). F6 cadence
continues independently as a diagnostic, with physical rows left to Caleb.
