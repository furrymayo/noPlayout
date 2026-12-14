# noPlayout checkpoint probe (test fixture)

PLAN §2.13.6 load-frontier edge test 3, ADR 0144 §11, ADR 0149 §8, ADR 0153. Owned by package R.

A TEST-ONLY wrapper over the real Designed runtime: `probe.ts` takes the runtime factory
(`createDesignedRuntime`) and `document.json`, and returns an OGraf graphic plus hooks. There is
no runtime fork and no hand-written graphic; the probe's effect counters are the document's
Number fields `a`, `b`, `c`, so they travel in the ordinary Designed checkpoint state and are
restored by the ordinary `v_noplayout_restore`.

Files

- `document.json`: a valid Designed document (checked by
  `crates/noplayout-core/tests/designed_recovery.rs`): three Number fields, each bound to the
  width of one rectangle (a bar whose width is the effect count), no fonts, assets or actions.
- `probe.ts`: the wrapper. Custom action `probe_bump { key: "a"|"b"|"c", hold?: boolean }`
  increments the counter for `key` synchronously at the action's own timestamp (one
  `updateAction` on the inner runtime) and, when `hold` is set, keeps the call's promise
  unresolved until `hooks.release(key)`. `hooks.rejectNextRestore(n)` makes the next `n`
  `v_noplayout_restore` calls answer 500 without touching the inner runtime. When a 2D canvas
  context exists (CEF) the counters are also drawn as a pixel patch in the recovery-probe
  geometry (9 × 8 cells of 16 px: bits 0–15 a, 16–31 b, 32–47 c, 48–63 zero, 64 even parity,
  65–71 sync 1010101) so a frame judge can read them.

Scenario (deterministic, `web/host/designed/checkpoint-probe.test.ts`, real HostRuntime and
real Designed runtime under happy-dom)

1. Dispatch A (`seq` n) and B (n + 1), both held. Request a checkpoint: `CheckpointDeferred`.
2. Release B: still deferred, no cut (A pending).
3. Release A: the cut is taken at that boundary, `frontierSeq = n + 1`, `cutTs` after A
   resolved, state counters a = 1, b = 1, c = 0. Dispatch C (n + 2): no second cut.
4. A fresh page fed `{checkpoint, journal: [C]}` shows a = b = c = 1 with exactly one executed
   call (C); its own cut at n + 2 agrees.
5. Variant: C dispatched while A is held → no cut until A, B and C all resolved,
   `frontierSeq = n + 2`, empty tail; the fresh page executes nothing.
6. No stored cut ever names a frontier at or above an unresolved call. A fresh page whose graphic
   rejects the newest cut sends `CheckpointRefused { …, reasonCode: "restore_refused" }` naming
   exactly that cut and stays unsynced; the engine's resend with the older cut and the tail after
   it restores and syncs. (The engine side of that resend is covered by
   `crates/noplayout-core/src/hostbus/tests.rs`.)

Not yet exercised: the same scenario on a real CEF page through the engine (ADR 0149 §7/§8,
ADR 0154). That needs E's generator to emit `graphic.mjs` for this document with the probe
wrapper attached (`globalThis.__noplayoutCheckpointProbe` for the hooks) and an OGraf manifest
declaring `v_noplayout.recovery: "checkpoint"`; neither is a normal export path.
