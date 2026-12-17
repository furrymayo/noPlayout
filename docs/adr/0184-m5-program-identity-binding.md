# 0184. Test-build-only program/editor identity binding from real authoring receipts

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-15
- **Deciders:** franky (t_832ef315, R r8/r9 and r10/r11 rulings)
- **Related:** ADRs 0144, 0154, 0167; PLAN §7 M5

## Context

The ordinary Designed program path already has an Evaluation's segment/time, but no
numeric fixture/segment identity. Document revision is the own-export manifest marker's
`v_noplayout_designed.documentRevision`, not the channel revision. The host-bus action is
`Action.seq`, not channel completion progress. Initial load and checkpoint restore also
need that instance's actual load/frontier sequence, never another instance's `lastSeq`.

## Decision

### Compile-time gate and startup

Only a core/engine built with `NOPLAYOUT_M5_TEST_HOOKS=1` receives the build-script cfg
`noplayout_m5_identity`. Ordinary code cannot read the registry, supply the enabling signal,
serve the helper injection or select the identity serializer. Runtime environment variables,
settings, API fields, query parameters and page messages cannot turn an ordinary build into
this build. No new public protocol or settings field enables it.

The test-build engine's server startup reads `NOPLAYOUT_M5_IDENTITY_REGISTRY` exactly once, before opening
its profile/listener or launching children. Missing/unreadable/invalid input aborts startup
with the missing env name, or the path and reason. There is no default registry or silent
patch enablement. The env lookup/name and injection live inside cfg-only Rust code.

### Registry from authoring receipts

Schema: `schemas/m5-identity-registry-v1.schema.json`. Golden illustrative example:
`fixtures/designed/identity/registry.example.json`. These examples are not authoring evidence.

The JSON object has exactly `format: "m5-identity-registry/1"` and `documents`, an array of
objects with exactly `documentId` (string), `fixture` (integer 1..8), and `segments` (map from
actual authored segment IDs to integer bytes 1..255). Unknown record keys, duplicate
`documentId`, duplicate segment byte in one document, wrong types and out-of-range bytes
are errors. Duplicate JSON member keys are rejected, including segment-map keys. Uniqueness
of document IDs and segment byte values is enforced by the Rust parser in addition to the
structural JSON schema. Bytes may repeat across different documents.

| Authored fixture | Byte |
| --- | --- |
| F1..F7 | 1..7 respectively |
| F4-linked (a different document) | 8 |
| Unregistered document | 0, with segment 0 |
| Registered document, no evaluated current segment | Its fixture byte, segment 0 |

The engine/page never derives a segment ordinal. K writes segment bytes from the real
receipt's authored `segments` array, conventionally its 1-based positions. Zero is never
an expected fixture in the judge. A test-build document missing from the registry paints
fixture0/segment0 with its real revision/action/time; it is decoded and fails identity,
not silently skipped. An evaluated segment absent from a registered map clears the patch
and logs an error rather than inventing an identity.

K's follow-up writer must preserve each scenario's actual receipt/document ID and the
actual segment IDs, enforce the table and ranges above, write the registry before starting
the dedicated test-hook engine, and pass its absolute path in the env above. Re-authoring
or changing IDs requires a new registry. `scripts/m5/api_author.py` is not changed here.

### Read-only state/serialization seam

The cfg-only library response recognizes a real own-export manifest and binds document ID,
document hash and documentRevision to that exact generated module. An ID/hash mismatch at
the factory fails closed. The injection does not rewrite on-disk exports or the ordinary
embedded runtime produced at this head;
only the test-build HTTP response appends a separately source-digested compiled helper and
wraps the existing `createDesignedRuntime` binding. Test-build `renderer.html` and
`editor.html` responses supply `__NOPLAYOUT_M5_IDENTITY`; the helper selects the program
or private editor presentation, never the ordinary channel preview. Test-build module
responses are not cached. Ordinary responses supply neither signal nor helper.

The test-build host-bus serializer adds namespaced method metadata using the existing
`Action.seq` or replay journal entry's own sequence. Load metadata travels in the existing
render-characteristics object. Snapshot construction supplies that instance's `load_seq`
and selected checkpoint's `frontier_seq`; the helper uses the former for load and the latter
for snapshot restore, then the actual replay tail sequence. A live sequenced restore-shaped
action retains its explicit Action.seq instead of the snapshot seed. It does not replace a method envelope,
change the journal/state, sample a clock, add a counter or use snapshot `lastSeq`. The
ordinary build aliases its original serde serializer directly. No program pump, guard,
lead, scheduling, timeout, recovery policy, preview policy or OUT behavior is changed.

### R11 amendment: private editor plane and its own acknowledged action

The editor painter consumes the SAME Evaluation as its existing surface paint, with that
evaluation's segment ID and the editor timeline `time` passed to evaluate. Both planes
use segment-relative milliseconds: `runtime.ts` evaluates the editor at
`advance(currentSegment.startTs, time)`; `evaluator.ts::evaluate` returns elapsed time from
that segment start, bounded by its duration. Encoding is the existing rounded u64
microseconds, not an absolute-document-time conversion. No additional clock, evaluation,
animation-frame request or post-capture stamp is permitted.

Private document bytes come from `http/editor/transport.rs::build_draft` after the load
route checks `saved.revision == documentRevision`. `drafts::Inventory` uses the real
`package::build_preview` own-export marker: document ID, sanitized document hash and the
validated revision. The cfg-only private module response matches that marker to an
immutable saved own-export in Library and the same registry entry. A changed draft hash,
unknown document or unmatched saved export paints fixture0/segment0 with real revision,
action and evaluation time. Neither document names nor a synthetic revision can bind it.

R11 corrects the r10 assumption: CR1 Seek/Resume has NO restore frontier. The action is
the last private Host `Action.seq` successfully applied in that session. SessionBus queues
the real action and commits its retained identity only for a matching instance/generation
`HostUp::Result` with a successful status. Issuance, failure and unanswered actions do not
advance it; connection reset does not reuse an old page's applied identity. The session
then emits a cfg-only passive `EditorIdentity` notification, keyed by instance/generation,
with that exact retained u32/null value. The helper consumes it without evaluating,
drawing, reading a clock or requesting a frame. Local method completion alone cannot
advance the painter, so a late Result discarded after timeout cannot create a second
source of truth. The ordinary private page has only an optional metadata sink, with no
painter implementation and no server emitter. No counter or command domain is added.
Capture copies the retained session value at the actual native capture, before
the existing CR1 cleanup/restoration, not from a later HTTP or playout snapshot.

Every EditorCommand leaves action unchanged, including Seek, Resume, Pause, Loop and
SetData. `loaded.command_seq` and the adapter `commandSeq` remain paint/control counters
only and are never encoded. The existing Designed UI's “Try an action on the preview” is
unsequenced: `web/ui/edit/panels/DataFieldsPane.svelte:125` sends preview Play or preview
data; `http/editor/controls.rs:21-45` and `preview/control.rs:91-114` map them to
EditorCommand Play/SetData. They therefore do not advance this field. A later sequenced
Host Action through SessionBus does, provided its Result succeeds.

Under this cfg only, capture/capture-current responses include `m5IdentityAction` from
that retained identity; load/status/control and Coded load/play responses expose the same
session value (null until applied/representable). Capture omits the field if it cannot
represent an applied u32, which is an invalid receipt for the harness, never a default.
Ordinary response bodies and shared fixtures do not acquire the field. K takes the
expected editor action from the receipt of the capture it actually performed. The M5
judge receives it as a separate `expected_editor_action: u32`; editor action is not compared
to program action. See ADR 0167's amendment for the unchanged pixel/time requirements.

Revision and action are explicitly range checked with `u32::try_from` before injection;
invalid values become an invalid diagnostic binding, not a truncated/saturated value.
The page also checks integer/range before encoding. An invalid frame clears any old patch,
paints no new patch and logs one error per reason per instance. Decode must then fail.

### One evaluation, fixed pixels

The ordinary program render branch evaluates once, paints that Evaluation, then synchronously
passes that same Evaluation's `segmentId` and `timeMs` to a private read-only sample sink.
It does not read the clock again or request another frame. Only the cfg-injected helper
supplies the sink. It paints an opaque canvas over [0,0,512,32] in that same pass. Timeline
microseconds are the nearest integer to that Evaluation's nonnegative `timeMs * 1000`.
The ADR0167 layout, central-cell decoder, reserved bytes, CRC32/IEEE, content tolerances and
all old tests remain unchanged. The normal runtime bundle does not import the encoder.

The helper retains at most128 evaluated observations for a test-build-only read request
`__m5_identity_samples`; these are evidence, never pixel inputs. They include the original
evaluated segment ID/time. No checkpoint state or presentation data is added to the graphic.

## Verification and limits

- Shared committed packet vectors test TS bytes/CRC and every Rust-painted LSB-first pixel,
  including wide integer fields and zero/unregistered encoding.
- Strict Rust registry controls cover the parse-error classes. Identity tests exercise
  non-ordinal registered bytes, no-current-segment, unregistered zero, out-of-range no-paint,
  one-error reporting, and independent load/restore/tail sequences despite unrelated lastSeq.
- Ordinary-engine real-router negative control returns byte-identical HTML despite query
  attempts; ordinary runtime creates no patch. Release `strings`/symbols must exclude the
  signal, helper global and registry env name. Rlib metadata is not executable code.
- The ignored `noplayout-oracle` native target `m5_program_cef` drives real Edit API create,
  private preview/capture, Save and export, builds its registry from that exact authored
  document's fresh IDs, then imports the unchanged export into ordinary program renderers.
  Its driver uses isolated disposable profiles with NDI disabled; no live profile or M2 access.
- Rust decodes the output process's lossless BGRA crop without modifying pixels and matches
  every judged frame's fixture/revision/action/segment and timeline against actual evaluation
  observations. Initial unpainted startup slots and all failed runs are retained; after the
  first valid patch a decode failure is fatal. The pre-teardown window is fixed before the
  evidence-read action. Registered and unregistered controls require multiple decoded times;
  the ordinary engine must leave every pixel's RGB black in the reserved region despite the
  offered registry env and query. Frame and time counts prevent vacuous success.

These are software/Studio checks, not physical NDI qualification, full-raster content scores,
M2 stability/co-load acceptance or a replacement for K's four-plane sender/receiver adapter.
K still owns authoring-receipt registry production and that adapter. No acceptance is implied
merely by writing this ADR; kept test logs/receipts establish what actually executed.

## Rollback

Revert this additive feature-branch commit and its test-only helpers together, rebuild the
normal web artifact and ordinary engine, and keep the prior program/recovery implementation.
Do not retain a test-hook engine with a mismatched runtime/helper/registry. No production
profile, journal, published archive or schema migration is needed for rollback.
