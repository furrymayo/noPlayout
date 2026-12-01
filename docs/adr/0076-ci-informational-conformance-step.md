# 0076. CI: an informational conformance step on macos-arm64, never a hidden one

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-29
- **Deciders:** Caleb (D-027, the lane decision); franky (how the workflow expresses it; rework C
  t_aa650fa5 of PR #2)
- **Related:** PLAN.md §8.1; D-019, D-025 (2), D-026, D-027; ADR 0069, 0070, 0072

## Context

D-025 (2) and D-026 kept the macos-arm64 conformance step required. At the heads after ADR 0073
it still failed in 7 of 8 runs, 10 of the 15 FAILs on starvation of the 3-vCPU runner (renderer
recoveries far from any page load, no injection). The Mac Studio and the M2 mini pass the same
cases. Caleb chose (D-027) to make that lane's conformance informational, keep its build, fmt,
clippy and unit tests required, and gate macOS on an M2-mini S7a run in the PR instead.

The workflow already had informational lanes (windows, macos-x64) through
`continue-on-error: ${{ matrix.conformance == 'informational' }}` on the one conformance step.
That made a failing informational run show a green check: rework C's re-review found the
conformance step failing on all four lanes with two of them reading green.

## Decision

1. `macos-arm64` gets `conformance: informational` in the matrix. linux stays `required`;
   windows (S4/R13) and macos-x64 stay `informational`.
2. Two named steps instead of one: **Conformance + pixel tests (required)** runs only on a
   required lane and fails the job like any other step; **Conformance + pixel tests
   (informational, does not gate)** runs only on an informational lane with
   `continue-on-error: true`. Both run the same command with the same diagnostics
   (`NOPLAYOUT_RENDERER_STATS`, `NOPLAYOUT_CONFORMANCE_KEEP_LOGS`) and print every case.
3. A **Conformance result (informational lane)** step reads the informational step's real
   `outcome` (not its `conclusion`, which `continue-on-error` turns into success) and writes it
   as a `::notice` (passed) or `::warning` (FAILED) annotation and into the job summary. A
   failure is visible on the run page without opening the log.
4. `continue-on-error` is on that one step only, never on the job: a build, fmt, clippy,
   unit-test or self-test failure still fails the macos-arm64 lane.
5. The conformance artifacts upload after either step.

## Consequences

- A PR can merge with macos-arm64 conformance red. The compensating gate is D-027's M2-mini S7a
  run (Aqua, double-click kit) before each merge touching renderer, host or recovery code, with
  the results in `docs/spikes/results/` of the PR.
- Reviewers read the annotation or the job summary for the informational lanes' real result;
  the green check of an informational lane says nothing about conformance.
- When S4/R13 prove the Windows CEF tests, windows moves to `required` by changing its matrix
  value only.
