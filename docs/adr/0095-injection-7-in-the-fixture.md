# 0095. Injection 7 (frozen time base) is the fixture's: a `freeze` custom action on `frame-oracle`

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker C (t_2d28b380)
- **Related:** PLAN.md §5.5 ("(7) freeze the fixture's time base for 10 frames while `n` still
  advances"); ADR 0048; `fixtures/frame-oracle`; `crates/noplayout-oracle/src/layout.rs`

## Context

Seven of the eight injected faults are output-side (`NOPLAYOUT_FAULT_INJECT`, a `fault-inject`
build). Injection 7 is a page-side fault: `s` stops while `n` advances. M1's dump tests inject
it from their synthetic painter, so the real graphic never had it ("7 is the fixture's",
STATUS.md), and a real-CEF receiver run (M2 task 7, S1b) could not inject it at all.

## Decision

`fixtures/frame-oracle` gains one custom action, `freeze` with `{frames: N}` (default 10,
1…1000), declared in its manifest. For the next `N` `requestAnimationFrame` callbacks the
graphic uses the first frozen callback's timestamp for `s` while `n` keeps advancing; nothing
else changes (patches, alpha patch, ramp, box). The end-to-end receiver test sends
`ctl custom 10 freeze {"frames":10}` once the receiver is judging. The dump tests keep their
synthetic painter (no CEF there). The fixture is ours (a test graphic, not a byte-identical
third-party copy), so the "never reformat fixtures" rule does not apply; its geometry is
unchanged, so `layout.rs` is unchanged.

## Consequences

- The eight faults can all be injected against a real renderer, output and receiver.
- A `freeze` on air is a test action only; the fixture is not shipped as a graphic.
