# 0081. Un-premultiply: one thread at 1080p, two above; a plain `harness = false` bench

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker A (t_2d28b380), under Franky's M2-D1
- **Related:** PLAN.md §2.10.1 ("split over 2 worker threads per channel if one is too slow;
  budget ≤ 3 ms per 1080p frame"), §7 M2 task 2 ("criterion-style bench"); M2-D1; ADR 0009

## Context

PLAN §2.10.1 leaves the thread split to measurement. `cargo bench -p noplayout-pixels`
(release, Apple Silicon, 200 iterations, ms per frame p50 / p95 / max):

| Row | 1080p, 1 thread | 1080p, 2 threads | 2160p, 1 thread | 2160p, 2 threads |
|---|---|---|---|---|
| FillAlpha + Unshaped | 1.28 / 1.32 / 1.36 | 0.72 / 0.76 / 1.01 | 5.10 / 5.20 / 5.87 | 2.73 / 2.96 / 3.98 |
| FillKey + Unshaped (M1 dump row) | 1.42 / 1.47 / 1.54 | 0.80 / 1.09 / 2.36 | 5.68 / 6.31 / 8.08 | 3.54 / 5.02 / 6.49 |
| FillAlpha + Shaped (copy) | 0.15 / 0.17 / 0.19 | – | 0.63 / 0.68 / 0.74 | – |
| FillKey + Shaped (copy + key) | 0.61 / 0.65 / 0.70 | – | 2.40 / 2.54 / 3.36 | – |
| KEY expand to BGRX (sender thread) | 0.09 / 0.10 / 0.12 | | | |

The split halves the p50 at 1080p but worsens the tail (2.36 ms against 1.54 ms): the helper
is a `std::thread::scope` thread spawned per frame at normal priority while the pacer is
elevated, so it inherits the host's scheduling noise.

## Decision

1. `SPLIT_PIXELS = 1920·1080 + 1`: at 1080p and below the conversion runs on the pacer thread
   alone (1.3–1.4 ms, under half the 3 ms budget, deterministic); above 1080p the
   un-premultiplying rows split over two threads (2160p: 2.7–3.5 ms instead of 5–6). The
   copy-only Shaped rows never split. `convert_with(…, split)` exists so the bench compares
   both and a later measurement can move the threshold without touching the callers.
2. The bench is a plain `[[bench]] harness = false` binary on `std::time::Instant` printing
   p50 / p95 / max per row at 1080p and 2160p, plus the KEY expansion and the monitor helper.
   criterion is **not** added: it would bring a large dependency tree through `cargo deny` for
   a number the plain bench already reports, and PLAN's budget is a single ms figure.

## Consequences

- One 1080p FillKey channel costs the pacer about 1.4 ms per slot for conversion; a dump
  running beside NDI with a different row (CI only) adds one more conversion.
- Re-measure on Windows and Linux reference machines before M6 (`TODO(M6)` is not left in
  code: the threshold is a constant with its measurement in its doc comment).
