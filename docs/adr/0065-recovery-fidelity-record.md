# 0065. Recovery fidelity record: engine-fed exposure, parent sidecar capture, divergence handling

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** franky (rework B t_820e54ac of PR #2)
- **Related:** PLAN.md §2.13.3a, §2.13.4; ADR 0052, 0058, 0059, 0060, 0062

## Context

PLAN §2.13.3a defines the fidelity of each page's copy of each live instance, per-timer
exposure from the graphic's declaration (manifest `v_noplayout` or the package sidecar
`noplayout.recovery.json`), the clock bound `L = t_rebuild − t_expose`, and three standby
states. Building it left four questions the plan does not settle:

1. A page rebuilt by replay (`replayed`) later receives actions live. Is a timer whose first
   entry point arrives live after the rebuild exposed in that copy?
2. The library imports one graphic folder at a time (ADR 0060), but the Basketball sidecar
   sits at the package root, one level above each graphic's folder. How does it reach the
   imported snapshot and its version hash?
3. What marks a standby `diverged` before the output's thumbnail compare exists, and what
   happens to a standby that keeps diverging?
4. Where does a page's own claim about its fidelity count?

## Decision

1. **Exposure is computed once, from what the engine replayed into the page.** At
   registration the engine walks the `Snapshot` it sends (load + journal up to the cut,
   skipping quarantined entries, merging `updateAction` data for `dataTrue`) and exposes each
   timer at the `ts` of its first matching entry; `L` uses the snapshot's server time as
   `t_rebuild` and is fixed there. Actions after the cut reach the page live (ADR 0062) and run
   in real time in that copy as in every other, so they expose nothing. A `live` load creates a
   `live` record; nothing else changes a record until the instance ends.
2. **A single-graphic import captures the immediate parent's `noplayout.recovery.json`**, and
   only that file: a regular file (no link, no special file), inside the import budget, copied
   to the snapshot root unless the folder has its own. It is then a package file like any
   other and part of the version hash. Precedence when resolving: manifest `v_noplayout`, then
   the nearest sidecar entry for the manifest `id`, then the implicit `self` timer. A malformed
   declaration fails the import; a URL outside the library resolves to the implicit timer
   (conservative), never to a fetch.
3. **`diverged` = the bus saw a replay or mirror divergence from that page** (ADR 0062's
   counters, per result). The supervisor rebuilds a diverged standby once; if the replacement
   diverges again it is kept and promoted on a failure as **Ready, inexact**, never Exact
   (§2.13.4: still the better option than a cold restore). The output-side thumbnail compare
   (§2.4a) will feed the same flag when it lands.
4. **Fidelity is derived only from how the engine fed the page.** Result payloads, page
   messages and manifest fields read after import never change a record. Checkpoint requests
   go only to checkpoint-declaring instances.

Each failure record in Health carries the standby's eligibility at detection and the flags of
the copy put on air, and the supervisor `View` carries the active page's on-air flags, so a
`replayed` copy with an exposed timer is never presented as exact.

## Consequences

- A data-fed or freshly re-taken instance stays exact on every page; only timers already
  running when a page was rebuilt are flagged, which is what §2.13.6 cases 1, 5, 6 and 7 test.
- Importing a graphic folder from a directory that happens to hold a sidecar picks it up; the
  file is visible in the snapshot and Health says "recovery declared by sidecar".
- Divergence from result status classes is coarser than the thumbnail compare; it can only
  make a standby less eligible, never more.
