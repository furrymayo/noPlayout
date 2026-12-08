# 0139. M4 UI integration: shared view state and deterministic acceptance observations

- Status: proposed (accepted when Caleb approves the PR)
- Date: 2026-12-07
- Deciders: franky, card t_d0d66944, M4-I3
- Related: ADRs 0128–0138, 0140; common-ui items 9, 10 and 14; D-054

## Context

The UI packages were developed against the same U0 contracts but independently.
Combining the files alone left the right-column snippets unfilled, two channel
choices and two Ctrl+Enter hooks. Mounting the actual composition also exposed a
cold-cache Svelte error: derived reads started a request that mutated reactive
manifest state synchronously. Pre-seeded package fixtures had not exercised it.

The wire freshness test sampled the initial show while its real background save
could still be in flight. The completion changes autosave and the event revision;
a loaded test runner could observe either saving or saved. Rename also started
an asynchronous write, making the subsequent listing's name/time race the save.
These are observation races, not evidence that autosave should become synchronous.

The F evidence includes a historical C1 state/picture mismatch that outlasted its
pixel deadline. The kept image is not the empty/sponsor reference or either
settled matchup calibration. It contains a full-frame changed image; the log
contains no frame/state correlation that can prove its cause. Forty new C1
repetitions (including a run overlapping the core suite) did not reproduce that
persistent failure. Live frame traces do reproduce the shorter observation race:
HTTP reports sponsor-only while the first two fresh monitor observations still
fail the expected pixel rules; the next two pass, within 854 ms in one run.

## Decision

1. Compose U1's grid and U2's panels in `PlayoutWorkspace.svelte`, which the app
   route mounts. Keep each package's component tests and add a composed mount test.
2. Use U1's view state for both grid and U2 tabs/strip, with the selection identity
   of a pinned tab. Keep one shell action registry, including Ctrl+Enter. A tab
   choice cannot silently leave the grid's add target on another channel.
3. Manifest cache getters are pure. Component effects request manifests; request
   identity and engine generation prevent a late response from filling an
   invalidated cache. Explicit retry invalidates and triggers those effects.
4. Both preview-renumber and token rotation are served routes, guarded against
   the regenerated OpenAPI document. Renumber types/fakes follow the real engine's
   object assignments and range, with nullable message. The wire fixture includes
   a populated preview and an actual non-empty `channels` WebSocket frame checked
   against exactly `PlayoutSnapshot['channels']` by TypeScript.
5. The wire fixture waits for actual startup save completion before initial
   health/snapshot sampling, then explicitly requests and awaits the rename save
   before listing. Preserve exact state/revision/byte equality. Normalize only
   identity/time/profile values; a separate test proves revisions and autosave
   survive normalization unchanged and the output-clock epoch is not rewritten.
6. Pixel sampling uses one credited monitor stream, discards the initial cache,
   and requires two successive fresh frames to satisfy the unchanged state-derived
   pixel rules. Recheck channel occupancy/step/identity during observation (journal
   length may grow after a live-data Result without changing those facts). Record
   every attempted frame's match/streak/time. Keep the existing three-second
   pixel deadline and all pixel thresholds; no extra sleep or product timing edit.
   Stable wrong pictures, isolated matching transients, cached-only matches and
   concurrent state changes are negative controls, never successes.

## Consequences and limits

The probe now proves expected content on successive actual output observations,
not that two arbitrarily chosen frames must reflect a preceding HTTP response.
It does not prove that the historical api-5 failure had only this cause. That
persistent failure remains unattributed and must not be called a fixed engine
bug or a demonstrated harmless flake. No timing path, harness parser, environment
name list, launch profile, immutable graphic bytes or dependency is changed.

Real-process functional gates do not replace the reference mini's NDI/keyboard
runs, timing acceptance, or Usopp's native visual review. Rollback is first-parent
reverts of the integration merges and the following integration-fix commit.

## M4-I5 integration amendment — 2026-12-07

- Main's pump ADR retains 0132; the UI schema-form ADR is 0140. I4's dated
  ADR 0138 reconciliation remains authoritative for timing/harness code.
- Compose A's engine-owned `takeSeq` and held status with B's selected-id/channel
  pair pin comparison, ordered transport chain, data flush and centralized glyph.
  I6 replaces the unbounded I5 test with the real keyboard PB3/Q1 late-held regression
  and Q2's hung-TAKE OUT/CLEAR ALL deadline; bounded release is specified in ADR 0142.
- F's fixed-content references and half-second, 99% settle refine decision 6:
  every capture discards its initial relay cache, BOTH fresh settled images must
  meet the same state-derived pixel rules, and the final channel occupancy/step/
  identity must still match (journal growth alone is allowed). Attempt summaries
  remain in frame-sync JSON. Diagnostic five-second recovery never changes FAIL
  to PASS. Keep the three-second sample budget, reference thresholds and all five
  stale/wrong/transient/state negative controls. No engine/frame-path change.
- Three I3 intermittent failures are rig races, not established product defects:
  RossTalk released a free-port probe before acquiring its socket set; the HTTP
  suggestion test re-bound an advisory port after its successful probe had been
  released; the events test sampled rev before asynchronous SaveDone. The rigs
  now pass owned sockets through cfg(test) acquisition seams, observe and retain
  actual suggestion sockets until repair, and wait on Saved before the upgrade.
  The public suggestion still releases its sockets immediately. Apply/startup/
  repair status checks, TCP cap/closure assertions and exact events revisions
  stay intact; the sibling IPv6 suggestion test uses the same ownership rule.
  No sleep, retry of a failed assertion, serialized suite or weaker predicate is
  substituted for the requested 30 full-suite repetitions.
- `rebind.rs` deliberately forks startup port reservation under `cfg(test)` to retain the successful probe's sockets; production still releases advisory suggestions immediately.
