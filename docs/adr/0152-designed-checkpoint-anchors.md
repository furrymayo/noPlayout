# 0152. Designed timestamp anchors and synchronous checkpoint state, initial slice

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package R)
- **Related:** PLAN §2.13.4, §4.3, §7 M5 task 2; ADRs 0056, 0059, 0144, 0149, 0151

## Context

Exact replay needs the action's original time and explicit animation intent. The frozen
DesignedState shape contains anchors, not elapsed deltas. Checkpoint capture must not observe
a later update that starts while its returned promise is awaiting a consumer.

## Decision

1. Capture a structured clone synchronously inside the checkpoint custom action, before
   returning its resolved promise. Store E's exact playback-byte fingerprint unchanged.
2. Validate checkpoint identity, data, known property kinds, segment/transition references and
   clock anchors before replacing runtime state. Reject bad restore with a failure; do not
   silently initialize defaults or claim exactness.
3. Use monotonic microseconds within a run and UTC across runs, clamping negative elapsed time.
   Internal clocks retain running/value/timestamp anchors. Data-source clocks hold their value.
4. Requested cut intent comes from optional skipAnimationRequested when supplied; transport
   skipAnimation only controls waiting. The missing HostRuntime population of that field is
   still R work, not implemented by this initial runtime slice.
5. Keep editor evaluation observational and private to the factory's injected controller.
   Canonical seek evaluates preceding segments through their terminal times without changing
   the OGraf state checkpoint. E's separate session adapter is still pending.
6. Adapt ograf 1.2.1's required currentStep typing locally, because ADR0144 requires ended
   results omit it. No frozen contract or dependency is modified to manufacture an ended step.

## Verification and limits

The new tests compare every evaluated property and clock across seeded live, checkpoint-tail
and original-load replay paths at equal server time. They also check synchronous capture,
explicit cuts versus forced skip and transactional refusal of malformed state/data. These
sequences use forced transport skips to avoid real-time waiting; they are not real host/CEF
recovery runs or exhaustive coverage of all legal property combinations.

Host scheduling, overdue reporting, settled frontier validation, bounded persisted history,
structured failed-restore reporting, automatic older/load fallback and checkpoint-probe are
not implemented by this slice. ADR0149 remains the binding target. ADR0153/0154 are reserved
for that implementation and actual CEF evidence, not written as if completed.

## Alternatives considered

Reading performance time at replay receipt or treating every forced skip as an explicit cut
would erase original animation history. Capturing after await could include actions beyond
the host frontier. These approaches are rejected.

## Rollback

Revert the additive R slice. No engine journal, clock source, recovery threshold or authority
policy changed, so no persisted-state rollback or deployment operation is required.
