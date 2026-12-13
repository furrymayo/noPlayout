# 0176. CI runs on pull requests and main, not on every branch push

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky, card t_14701dd0 (raised by rayleigh); Caleb approves the PR
- **Related:** ADR 0032 (licence gate, "on every push"), PLAN §8.1 (triggers) and §8.2 (the private-phase
  plan already had no feature-branch `push`), D-003, D-027

## Context

`ci.yml` ran on `push` to every branch and on `pull_request`. A branch with an open PR therefore
ran the whole workflow twice per push: four build lanes (two of them macOS) plus cargo-deny. Each
work branch was also built on every push before anyone asked for it. With several workers pushing
in parallel the hosted macOS runners became the queue: on 2026-12-08 eight runs had waited
15–75 min, and PRs #17/#18/#19 waited hours for their macOS lanes.

`gh run list --workflow ci.yml` over the 7 days to 2026-12-08 15:17 UTC: 482 runs, of which 358
were `push` runs on branches other than `main` (97 of those on branches that also had PR runs). The
other 124 were `pull_request` (86), `push` to `main` (32) and `schedule` (6).

## Options considered

1. **Keep `push` on every branch.** No change in coverage; the macOS queue stays.
2. **Run the full workflow on `pull_request` and `push` to `main` only** (plus the nightly
   `schedule` and manual `workflow_dispatch`). Removes the duplicate push+PR run and the
   per-push runs on branches nobody has asked to merge.
3. **Cut the matrix** (macOS lanes on PRs only, or informational) to save runner time. Lowers what
   a merge is checked against; rejected (the card asks that every lane stays required).

## Decision

Option 2. `on:` is `pull_request` (all default types, so drafts run too; still never
`pull_request_target`), `push: branches: [main]`, the nightly `schedule`, and `workflow_dispatch`.
Nothing inside the jobs changes: same lanes, same steps, same required/informational split
(PLAN §8.1, D-027), same caches (keys and save rules unchanged), same `concurrency` group per
ref with `cancel-in-progress`. cargo-deny still checks every PR head and every `main` commit, so
ADR 0032's gate holds for everything that can merge; only its "on every push" wording narrows to
"on every PR and main push".

A branch that needs CI before it has a PR opens a draft PR or runs
`gh workflow run ci.yml --ref <branch>`.

## Consequences

- Expected load (same 7 days): about 69 runs/day → about 18 runs/day, i.e. about 138 → 35
  macOS jobs/day. A PR update now costs one run instead of two.
- A work branch with no PR gets no CI until someone opens a (draft) PR or dispatches a run. Cards
  that need CI evidence before review must say which.
- Two runs of the same commit (push + PR) no longer appear by accident. Evidence that wants a
  second sample of a flaky lane (STATUS uses "PR run + push run" pairs) re-runs the PR run's
  failed jobs or dispatches a run; re-running an older run of the same PR still cancels the newest
  head's run (same concurrency group).
- Reversible by restoring `branches: ["**"]` on `push`.
