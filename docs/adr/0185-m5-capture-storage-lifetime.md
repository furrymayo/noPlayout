# ADR 0185: M5 capture storage and owned source lifetime

Status: proposed (accepted when Caleb approves the PR)
Date: 2026-12-15
Scope: M5 acceptance harness only; r20 disposition of natural-06.

## Context

The raw output capture trigger is a latched start, not a stop gate. Keeping that
owned program source alive during editor reference work accumulated unconsumed raw
tails. Natural-06 exhausted storage after eleven exact comparisons; it is a closed
infrastructure diagnostic. None of its rows earns qualification credit and its
fifth F6 IN pair remains unjudged. Existing raw evidence may be compacted only by
manifest, archive and full stream-decompression re-hash before raw removal.

## Decision

- Close the owned dumping program source after the phase's selected pairs have
  been retained. Acquire the unchanged editor references with a separate owned,
  non-dumping source. Preserve actual pixels, decoded-time seek, identity,
  acquisition, pairing, pixel judge and every existing deadline/tolerance.
- Before a new series, require at least 60 GiB free on the evidence volume. Between
  fixtures/phases and before each editor reference require at least 20 GiB. A
  refusal is `INFRA_STOP_DISK`, not a pixel/product failure. Receipt writes use a
  same-directory temporary name, flush/sync, and atomic rename; a failed write
  leaves the prior complete receipt intact.
- Once the dumping source is closed, hash every regular file in its dump, write
  `dump.sha256`, stream tar through zstd to a new archive, and stream-decompress
  and re-hash every file against the manifest. Only equality permits raw removal.
  Retain original raw data and failed archives on any error. Record before/after
  byte counts per fixture/phase. Refuse symlinks and existing archives/manifests.
- Natural-07 is a new, predeclared series, never a repair/resume of natural-06.
  Eight fixtures/order, F4 targets, twenty F6 points and ADR 0167 r17/r18/r19 rules
  remain unchanged. Export/binary reuse requires unchanged-source and exact hash
  proof, preserving the original execution head rather than claiming fresh API work.
- A Docker-dependent row first checks the local OrbStack socket. An absent socket
  yields `INFRA_BLOCKED_DOCKER` with its filesystem check, never PASS or a product/
  harness failure. Do not start, restart or reconfigure Docker/OrbStack. Continue
  independent non-container rows; recheck before a later optional attempt.

## Verification and limits

Fake-source regression observes unwanted raw growth with the prior lifetime, then
zero growth with the split lifetime while editor references still exist. Storage
controls exercise both inclusive boundaries, partial-write failure, real tar/zstd
round-trip and failed verification retaining originals. Native receipt control
injects a partial write and verifies the complete final name is unchanged.
Generated unit data is not pixel/NDI qualification. Cadence/receiver coverage stay
descriptive, with no cause attribution. No product, timing, clock, recovery,
physical-machine, staging or readiness authorization changes.

## Rollback

Revert the harness-only commit normally if required; never rewrite history or
relabel/re-sample closed evidence. Withhold qualification/push on an undispositioned
software failure. Preserve receipts, selected data, archives and manifests.
