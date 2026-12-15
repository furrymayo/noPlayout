# 0144. One bundled Designed runtime, timestamp evaluation and private editor controls

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §2.13.4, §4.3, §7 M5 tasks 2–5; ADRs 0056, 0059, 0113, 0143, 0149

## Context

The existing page host already passes `v_noplayout: {ts, replay, serverNow}` to OGraf calls.
There is no Designed renderer yet. Rendering separately in Svelte/WebKit would contradict
D-010, and generating a bespoke JS program per graphic would give preview and export different
implementations. Recovery must reconstruct running clocks and animation state, not just data.

## Decision

1. `web/designed/runtime.ts` is one static TypeScript runtime. Its public interfaces live in
   `runtime-contract.ts`; document types come from `web/shared/designed.ts`. A standalone Vite
   ES-library build emits ONE `web/dist/designed/runtime.mjs` with no external imports, source-map
   URLs, network dependencies or lazy chunks. A0 ships a throwing TODO(M5-R) entry and a build
   step, not a fake working graphic. The entry/bundle exposes exactly ONE NAMED export
   `createDesignedRuntime`, NO default export. R replaces its body; E appends the graphic's
   default HTMLElement class, with no rewriting of runtime source or duplicate default export.
   E owns engine embedding/generation. A0 checks that concatenation is syntactically valid;
   that test is not a working graphical export.
   The build also emits `web/dist/designed/runtime.sources.json`, containing an SHA256 over
   sorted runtime/shared-contract source paths+bytes and the output artifact hash. The source
   digest is SHA256 of each UTF-8 forward-slash relative path, NUL, decimal UTF-8 byte length,
   NUL and exact source bytes concatenated in lexicographic path order (no newline separator).
   Individual input hashes/lengths and artifact hash/length are in the version1 manifest.
   E verifies paths are contained, the expected source inventory is complete (not just the
   listed files), and all input/output bytes match. A self-consistent forged subset of the
   source inventory is not proof of freshness. E's core
   build.rs validates both and copies exact built bytes into OUT_DIR for include_str. If
   missing/stale it emits a named unavailable sentinel so pure core tests compile; preview/
   export refuses that sentinel, never substitutes working behaviour. K's release/kit gate
   rebuilds and refuses missing/stale/unavailable/TODO(M5-R) artifacts. These source and
   artifact checks are required, not an mtime-only freshness guess.
2. Generation is deterministic: bundled runtime bytes + canonical serialized sanitized document
   + a small default-exported HTMLElement subclass delegating OGraf methods to the runtime
   controller factory with mount:this AND E-computed documentHash. The hash covers the EXACT
   sanitized UTF-8 document bytes appended to graphic.mjs, including effective font fallback;
   R must not re-hash JSON.stringify(parsedDocument), whose number spelling can differ. This
   playback fingerprint differs from API draftHash of the full authoring draft. E uses one
   serialization/hashing path for both preview and export. The factory itself returns the typed controller,
   not an HTMLElement class. Asset URLs use
   `new URL(relativeHashPath, import.meta.url)`; there are no external module imports. One pure
   generator in E produces the byte sequence used BOTH by editor preview and exported graphic.mjs.
   Editor controls are injected by the private editor page when it instantiates that class;
   the exported class never auto-enables editing based on URL/query/global flags. A separate
   editor adapter may return a controller in its own process; ordinary OGraf hosts receive only
   the graphic methods. No editor seek/pause/loop action appears in the exported manifest.
3. Segment mapping: In=step0, ordered Step segments=1…n, Out is stop. From the initial -1 state,
   playAction defaults delta1, goto wins, target beyond the last step enters ended state and
   omits currentStep. Stop runs Out then resolves ended. Play/stop accept overlapping calls;
   each synchronously commits its state before its first await. Later calls supersede visual
   work but do not lose earlier side effects or leave an earlier promise unresolved. Use
   generation-bound finite action completion, not a shared mutable currentStep at resolution.
4. All time-dependent state is an anchor plus an action timestamp. Elapsed microseconds use
   mono.us when run ids agree, otherwise utcUs across engine restarts; clamp a negative elapsed
   difference to zero. `serverNow()` is sampled once per evaluated frame. Never accumulate
   requestAnimationFrame deltas, Date.now or setInterval ticks into durable state. In another
   host, anchor action receipt on performance.now and use the same local monotonic source for
   display. The fallback does not claim exact recovery in a host without our timestamp contract.
5. Tracks are evaluated by a pure function of saved base values, segment id, segment action ts
   and evaluation time. Scalar/colour interpolation and cubic-bezier timing are deterministic;
   other properties are discrete. WAAPI animations are created paused and their currentTime is
   set from that evaluator. Do not use animation.finished as the time authority (ADR0113).
   At rest, retain the terminal segment property state. An interrupted segment samples its
   preceding state at the NEW ACTION'S ORIGINAL ts, not replay receipt time. Tracks without
   an explicit time-zero key use that sampled entry state; before first/after last key hold
   entry/last value respectively. A key's easing applies FROM that key TO the next; the last
   easing is ignored, Snap holds until the next key. Group transforms/masks compose in parent order.
6. A data update merges changed fields. Evaluate prior transitions at update ts, bind the new
   values, then arm only transitions whose trigger value actually changed (deep typed equality)
   AND whose segmentId matches the current segment (an applicability filter, not a jump).
   Later transitions supersede overlapping property tracks from the sampled value at that
   action ts; unrelated tracks continue. Custom jump uses the same segment entry function as
   play; set-field uses the update function and its action ts. This single evaluator also drives
   seek, thumbnails and property-test state observations.
7. A transport replay forces skipAnimation, but that MUST NOT erase original time/animation
   intent. R adds optional `skipAnimationRequested` to the per-call v_noplayout context, copied
   from ORIGINAL params before HostRuntime adds its stale/replay override. Designed evaluation
   uses requested intent for durable cut-versus-animated state and replay context for rendering.
   Explicit live skipAnimation cuts to the segment end at its action ts; ordinary timed replay
   reconstructs the segment anchor and presents its current elapsed position after the tail.
   For other hosts, absent context means the actual skipAnimation argument is requested intent.
   Without this distinction cold replay would make a live mid-animation copy end early.
8. Internal clock state is `{running, valueAtTs, ts}`. Start changes stopped→running at action
   ts without rebasing an already-running clock. Stop samples value at action ts and freezes it.
   Set replaces valueAtTs at action ts and preserves the selected running state. Countdown is
   `max(0, valueAtTs - elapsedMs)`; count-up adds elapsedMs. The displayed unit is 1000ms for
   M:SS or100ms for SS.t. Count-up floors to displayed units; countdown ceilings so a positive
   remainder never displays zero early; exact zero is zero, minutes are unbounded, seconds
   padded in M:SS, tenths always one digit. Data-driven values are Number milliseconds and HOLD
   until the next update; never locally count when data is missing/stale (D-009). An internal
   clock with bound running/value fields rebases at that field update's original timestamp.
9. Every manifest declares `v_noplayout: {recovery: "checkpoint"}` and the two recovery custom
   actions. Capture synchronously clones JSON state before returning `{statusCode:200,result:state}`.
   State has its own version, document identity/fingerprint, typed data, loaded/playing/ended
   phase, segment id and timestamp, explicit-cut intent, segment entry/base properties,
   transition anchors and clock anchors. It contains no DOM,
   Animation, performance-origin-only timestamp or asset bytes. Restore validates version,
   fingerprint, ids, values and timestamps; applies at cutTs, accepts timed tail, then evaluates
   at nowTs. A bad state returns a failure (not silently reset to defaults); engine fallback is
   ADR0149. The load frontier initializes from the ORIGINAL loadTs and dataAtLoad before full
   timed replay; checkpoints shorten replay but never delete its head.
10. Editor controls are seek(segmentId,timeMs), play(segmentId), pause, loop and setData.
    Seek is observational and does not alter a playout journal or its clocks. It builds the
    selected segment's canonical entry state by evaluating preceding segments to their ends,
    then evaluates at clamped requested time; segment changes through play use real history.
    Loop restarts the selected segment from its canonical entry state, not cumulative effects.
    The editor maintains a private virtual-time anchor while paused/scrubbing; it never changes
    the engine clock or the program/standby host clock. Reference image and hidden selection
    filtering are editor presentation only, never different generated graphic bytes.
11. R owns `fixtures/designed/checkpoint-probe/`: a test-only wrapper over THIS runtime with
    latch-held A/B/C action effects drawn in pixel patches, a reject-restore hook and no runtime
    implementation fork. Test hooks are absent from normal exports. Capture effects exactly once
    after out-of-order completion; no checkpoint frontier includes an unresolved call.

## Verification and limits

R must implement deterministic random-sequence tests against fresh live/restored pages with
fixed seeds, random gaps/start/stop/set/update/custom calls and checkpoint/load-frontier paths;
compare every rendered property and clock to its displayed unit at the same server time.
Include exact duration/unit boundaries, zero/negative countdown clamp, interrupted transitions,
overlap, explicit skip intent, cross-run restore and clocks armed at load. Unit fake clocks
are not real CEF evidence; ADR0149 adds the real pages and K adds NDI recovery/pixel gates.

No host clock, renderer pump, guard, lead, detector or test tolerance is changed by A0. UTC
clock changes BETWEEN engine runs are not corrected by a monotonic clock from the previous
process; any stronger cross-reboot clock guarantee needs a separate Caleb decision.

## Alternatives considered

Per-export source generation, CSS timers, free-running WAAPI as durable state and public editor
custom actions all introduce a second behaviour or recovery hole. Replaying every call as a
terminal cut loses a mid-animation state. These are rejected in favor of timestamp evaluation.

## Amendment r12 (2026-12-15)

Decision owner: franky. This amends §3 completion readiness, not the segment time model.
OGraf v1 `playAction` says the resolve point “SHOULD indicate that the graphic is ready to
execute another action” and: “If the graphic has a long or infinite animation ... the
Promise SHOULD NOT wait for that long animation to finish, but instead resolve instantly
(or after an in-animation).”

ADR0062 bounds page graphic methods at 5000 ms; the engine deadline remains 7 s. Neither
bound nor ADR0062 changes. Designed segment durations have no schema maximum, so waiting
for an entire 65000 ms segment incorrectly produces a 504, prevents committed host step
state and defers checkpoints despite the animation already running.

The single named runtime constant `DESIGNED_COMPLETION_MAX_MS = 4000` reserves 1 s below
the page bound. R13 frontier review corrects the per-caller rule: OGraf's long-animation
readiness note is about play, whereas the host uses the stop result to remove the graphic.

- `playAction` and custom `jumpToSegment` use the entered segment's full duration:
  `durationMs <= 4000` waits its remaining original-timestamp duration (4000 itself waits);
  `durationMs > 4000` resolves at entry after synchronous state commit and `draw()`, with
  the same per-call payload/currentStep. This does not cut the visual timeline.
- `stopAction` waits until `min(durationMs, 4000)` from the stop's own original `ts`:
  remaining wait is `max(0, min(durationMs, 4000) - elapsedMs(serverNow, ts))`. An OUT of
  2000 ms still waits 2000 ms; 4000 and 4001 ms both wait 4000 ms. A 65000 ms OUT issued
  with its timestamp 1500 ms in the past waits only 2500 ms more, not another 4000 ms.
  This stop-only completion cap does not set explicitCut or shorten evaluator time.
- Explicit cut/skipAnimation completion remains immediate for every caller.

Reason: PLAN §2.7 / the playout actor disposes after the stop result, with an unchanged
5 s `OUT_DISPOSE_FALLBACK`. Resolving a long stop at entry would dispose immediately and
hide the OUT animation. OUT segments longer than 4000 ms are truncated at 4000 ms on air;
previously they played approximately 5 s with a 504 and fallback disposal. Neither the
actor nor its fallback changes. An editor warning for long OUT segments is a possible
later UI item; no UI work is part of this amendment.

Generation-bound completion, overlapping-call payloads and resolution of every earlier
promise remain unchanged. Visual tracks, clocks and evaluator time continue from their
original timestamps (ADR0113 and §5); a completion Promise is not the time authority.
No schema maximum, UI warning or private editor controller change is introduced.
Consequence for ADR0079: long play/jump segments are no longer Not-ready for their full
animation length; their methods are ready at entry while the visual animation continues.
Stops retain the capped readiness/removal interval above. Short play/jump segments retain
their existing readiness interval. ADR0149 checkpoint admission
still waits for genuinely unsettled calls; this amendment removes the unintended long
Designed method wait rather than weakening checkpoint admission.

Verification includes fake-clock 4000/4001/65000 boundaries, all three finish callers,
overlap and original-timestamp remaining time; the real HostRuntime invoke path must
commit a natural long take and allow a checkpoint without a 504. Real CEF additionally
qualifies a natural long take within 1 s, preserves a 2 s play's natural wait and requires
a natural long OUT stop to return 200 at approximately 4 s, not at entry or with a 504.
