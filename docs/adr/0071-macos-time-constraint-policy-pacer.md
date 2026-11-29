# 0071. macOS: the pacer and begin-frame threads run under the time-constraint policy

- **Status:** rejected (tried in PR #2 and reverted, 2026-11-28; see Outcome)
- **Date:** 2026-11-28
- **Deciders:** franky (rework C t_aa650fa5 of PR #2, C6)
- **Related:** PLAN.md §5.1, §5.3, §8.1; D-019, D-025 (2); ADR 0070; spike S1a
  (`docs/spikes/S1a-paint-pacing.md`)

## Context

`noplayout-frames::clock::elevate_current_thread` gave every elevated thread on macOS the
`QOS_CLASS_USER_INTERACTIVE` class, with a `TODO(M2)` to move the pacer to
`THREAD_TIME_CONSTRAINT_POLICY` if the M2 mini showed late wakes (S1a saw one 9–26 ms late
wake a minute there).

The macOS CI lanes show far worse. Every `PaintStall` log line on macos-arm64 and macos-x64
across five runs (46199356952 … 46211890998) reports the output pacer **late by up to
117–240 ms (most often ~128 ms) with hundreds to thousands of slots skipped**. The fault
injection `block-key@120` (the 120th slot sent) fired 26–30 s after the first paint on
macos-arm64 and 11–13 s on macos-x64, against 2–3 s on linux and windows, so
`recovery/output-recycle` timed out waiting for its K5. STATUS already named the same
"degraded timer" on the Mac Studio from a gateway shell (64–81 ms late). Both are processes
with no Aqua session, whose timers macOS coalesces; a user-interactive QoS class does not stop
that. A pacer that skips slots also stops taking paints for a while, which the K2g probe judge
can read as an unanswered probe: the false K2g recoveries on the macOS lanes (D-025 (2), the
"starvation" C6 lightened the harness for) carry the same late-pacer numbers.

Reproduced on the Mac Studio from the gateway shell: `recovery/output-recycle` reached its
injection at slot 962 (16 s) before this change and at slot 167 (2.8 s) after it.

## Decision

1. A new `clock::elevate_periodic(period_ns)` gives the calling thread, on macOS,
   `THREAD_TIME_CONSTRAINT_POLICY` with period = one slot, computation = a quarter of it,
   constraint = half of it, preemptible. If the kernel refuses, the thread keeps the QoS
   class and the process logs it. On Windows and Linux it is `elevate_current_thread`
   (unchanged).
2. The output pacer and the renderer's begin-frame thread use it. The per-plane sender
   threads stay on `elevate_current_thread` (their work is the sink's, not periodic).
3. This replaces the `TODO(M2)` in `noplayout-frames::clock`; S1a's M2 rows will show whether
   it also removes the late wakes on the mini.

## Consequences

- No threshold or detector changes. The pacer and begin-frame timing on macOS changes, so the
  2026-11-28 S7a reference result on the M2 mini no longer covers the head: one S7a-only run
  on the mini is needed before merge (card rule).
- A time-constraint thread that overruns its computation is preempted, and macOS demotes one
  that keeps using most of the CPU; the pacer's per-paint conversion is the largest cost, so
  S1a on the mini is the check.
- If macos-arm64 still fails in 2 of 3 push runs after this and ADR 0070, D-025 (2) applies.

## Outcome (rejected)

CI on macos-arm64, same head otherwise (0a654f3 and two experiment branches):

| Policy | Conformance FAIL (of 55) | K2g lines |
|---|---|---|
| none (QoS class, as before) | 6 | — |
| pacer only | 18 | — |
| pacer and begin-frame | 23 (PR run), 26 (push run) | 58 vs 4 at 68e78f1 |

With the policy the pacer was on time (late ≤ 7 ms, no slots skipped), but the renderer's UI
thread was busy far more often and paints stopped for 350–800 ms: the runner cannot carry the
full-rate output work and CEF at once, and the coalesced timer had been hiding that by doing
less work. The policy is reverted; the pacer and begin-frame threads keep the QoS class and the
`TODO(M2)` in `noplayout-frames::clock` stands. Whether macos-arm64 stays a required lane is
D-025 (2)'s escalation to Caleb.
