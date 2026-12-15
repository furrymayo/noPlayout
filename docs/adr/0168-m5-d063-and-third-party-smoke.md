# 0168. Apply D-063 pixel verdicts and Robin's executed third-party recipe

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** Caleb (D-063), franky (t_832ef315, package K)
- **Related:** ADRs 0148, 0166, 0167; D-036, D-063; PLAN §7 M5-F7

## Context

D-063 settles the previously pending NDI verdict in ADR0167: lossless editor/program
comparison stays binding at ±2 LSB; receiver verdict is differential through the same
codec. Absolute receiver error is still information, never an extra failure or a reason
to widen the lossless bar. The frozen package plan's Docker digest differs from Robin's
actually executed report and Dockerfile. The resume brief explicitly gives her recipe
precedence over that prose.

## Decision

The additive M5 judge now emits PASS/FAIL from differential pixels plus decoded identity
and rational-frame association. Missing reference is NOT_YET_EXERCISED, not PASS. A
separate lossless comparison is mandatory. `m5-judge` requires four bounded, tightly
packed premultiplied BGRA files and one strict sample.json: editor, program lossless,
received NDI, plain-sender received reference. Combined PASS needs both binding lanes.
Reject escaping/symlink/oversized paths, unknown JSON keys and undeclared encoding.
Raw captures remain the source; converting a cached monitor JPEG is never acceptable.

Third-party source is SuperFlyTV/ograf-server MIT commit
7a5bc8876d434df1cc3d05624c865aa8dfab39d2. Both Docker stages use
node:24-alpine@sha256:c20202e30389495313c0525dea9595a486ff2b09dda6bdf40bf95706e2498a54.
This is Robin's executed base, not the different digest in frozen plan §7. No new
upstream investigation, dependency or CI authority is implied. `prepare.py` checks the
actual detached HEAD and records git-archive, yarn.lock and LICENSE SHA256 values.
Build uses upstream Yarn4.9.1 and the recipe's frozen-lockfile command unchanged.

`smoke.mjs` accepts an actual F7 ZIP whose SHA matches its real-Tauri-authoring receipt,
or, for the r6 software lane expressly requested by franky, a real-Edit-API receipt
with create/load/save/export/download and vendored-schema reimport operations. API
receipts do not qualify Tauri gestures or physical NDI. Both paths require the same
independent captures and unchanged pixel/visibility/error assertions,
plus independent noPlayout reference PNGs for empty/load/play/step/update/action/stop/
clear. It uploads through the documented multipart route, opens the actual browser
renderer, waits for registration, asserts no noPlayout host extension, performs each
API action, takes two fresh full-raster screenshots per stage, checks a declared
content region against reference ±2 LSB and checks expected visibility and zero console/
page errors. Hash-change alone cannot pass. Non-local browser requests are blocked,
except the pinned renderer's stock online-indicator SVG image, with only its numeric
`t` cache-buster. The real upstream response status is retained; no fulfilled/fake
response, error filtering, image substitution or larger tolerance is permitted.
No controller UI or network CI lane is added; offline browser behavior remains a real
unexercised gate, not inferred from route blocking.

D-063 also selects System Events for native picker delivery ONLY. The driver must not
substitute API fixture creation or full System Events authoring. Native picker proof
awaits actual U transfer controls/approved E bridge and is not asserted by this ADR.

## Proposed r14 amendment: interruption-safe owned F7 lifetime

Every heavy stage runs separately and detached with an exit receipt; polling
calls remain below350 seconds. There is no combined foreground orchestration
budget that can silently interrupt F7 after API/native stages consume it.
Quiet-window gating still precedes each build, test, container and browser start.

The runner installs catchable termination handlers before creating its owned
server. Normal return, exceptions, KeyboardInterrupt/SystemExit and supervisor
TERM/INT/HUP all unwind one outer lifetime. Repeated signals during cleanup do
not interrupt that unwind. It reaps the owned local browser/client, verifies
exact container name/ID/nonce before any lifecycle action, independently verifies
removal, restores handlers and atomically seals PASS/FAIL plus the actual exit.
Missing cid publication is handled by exact-name/nonce inspection, never broad
container discovery. A daemon/inspection error is not evidence of absence.
Cleanup failure cannot suppress local reaping or the final failure receipt.

The Docker client has signal forwarding disabled: reaping that local process is
not a fallback container action when ownership or cleanup was refused. Existing
180-second server,150-second smoke,35-second readiness and five-second graceful
container limits are unchanged. No pixel/timing/tolerance or browser rule changes.
SIGKILL, host loss and a nonresponsive daemon cannot be made finally-safe; they
remain explicit unverified-cleanup failures, never assumed removal or PASS.

The interrupted r13 browser/report/logs remain unchanged. Its stale owned server
requires human cleanup; a new run uses a new nonce and ephemeral loopback port,
never attempts to clean another run, and stops on a blocking port/resource error.
Real signal controls use mocked Docker/children and are logic evidence only;
the fresh real F7 run separately establishes its pixels and exact-owned removal.
Rollback omits this harness amendment; no deployed product or profile changes.

## Verification and limits

New executable synthetic control proves binding lossless plus differential success
while absolute NDI fails, and missing reference fails. Two D-063 tests retain the
literal2LSB limit. Recipe tests reject missing *.ograf.json and unsafe ZIP entries.
Actual prepare verified the pin and hashes; actual Docker build succeeded on this Mac
with image8c14200dad54afc18d3998774e5036e07818dc950b15170336867a8319daece3
(cache reused). The r6 real-API lane authored and schema-reimported F1–F7 plus the
linked-F4 variant, captured independent native editor references (including all twenty
F6 points), and played its authored F7 in the pinned server. All eight stages passed
their two screenshot comparisons with zero console/page errors. The script creates
only its own uniquely named container, loopback-publishes its port, uses `--rm` plus
an in-container operation timeout, and removes/verifies that exact container in cleanup.
The authored F7 base is initially transparent, as required for Load before In.
amd64/offline CI, native picker delivery and physical NDI remain unexercised.
No tolerance or program timing/recovery behavior changed. Rollback omits K's additive
commits; no operator profile migration or deployed state exists.
