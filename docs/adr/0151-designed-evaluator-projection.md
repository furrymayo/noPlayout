# 0151. Designed evaluator and DOM projection, initial runtime slice

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package R)
- **Related:** PLAN §7 M5 tasks 2–5; §2.13.4; ADRs 0143, 0144, 0150, 0152

## Context

A0 provides frozen document and runtime interfaces and a throwing entry point. Preview and
export need identical evaluation, not independent WebKit and Chromium implementations.
This record accompanies an initial implementation slice; it is not a complete R acceptance claim.

## Decision

1. Put deterministic evaluation in `web/designed/evaluator.ts`, importing the frozen shared
   document model. The evaluator returns all properties and clock observations from immutable
   state and one requested timestamp. It never accumulates frame deltas.
2. Sample interruption state at the next action's original timestamp. Hold terminal track
   values; interpolate numeric and sRGB colour values; other values are discrete. Bezier
   inversion uses bounded bisection. A key's easing belongs to its following interval.
3. Validate complete data patches before replacing state. Seven field kinds use their declared
   defaults and restrictions; list binding fallback uses the same default index. Image values
   accept declared hashes or their exact contained package paths, not arbitrary URLs.
4. Project evaluated properties into one owned DOM subtree. Text uses textContent, images use
   declared assets, groups retain local child coordinates. Fonts use explicit packaged faces.
   Media URLs stay module-relative; the Vite build must not rewrite them into build-time assets.
5. Keep the standalone named factory/export/digest protocol from A0. E still owns module
   generation and embedding. There is no new dependency or change to the frozen interfaces.
6. Paused WAAPI projection, comprehensive clock-track semantics, asset-readiness failures and
   real CEF pixel proof remain unfinished in this slice. Direct DOM projection is not a waiver
   of PLAN's WAAPI requirement. Do not integrate this slice as complete M5 runtime support.
7. Clock value unit (franky D1, 2026-12-13). PLAN M5-F4 links a running Show clock variable,
   formatted clock → number in whole seconds, to the data-driven clock's Number field, while
   A0's `ClockProperties.valueField` reads milliseconds. The document gains one additive,
   optional clock property `valueUnit: "ms" | "s"`; absent means `"ms"`, so every A0 document
   keeps its meaning. `"s"` means the bound Number field holds seconds; the evaluator multiplies
   by 1000 once, where the field is read (`bound()`), so all ADR 0144 §8 arithmetic, clock
   anchors and checkpoint state stay in milliseconds. Validation on both sides refuses any other
   value and `valueUnit` without `valueField` (schema `dependentRequired`, Rust `validate()`),
   and `initialMs` stays milliseconds regardless of the unit. No S1, PLAN or wire change.
8. Handle geometry for the editor canvas (franky D4.1, 2026-12-13). The canvas needs element
   geometry with the preview off or unavailable (D-058). No wire change and no second evaluator:
   `evaluateTransforms(document, data, segmentId, timeMs)` in `web/designed/evaluator.ts` builds
   the editor's canonical state for `segmentId` (`canonicalState`, the same function the runtime's
   editor seek uses: every segment entered in order from a fixed origin so entry sampling carries),
   evaluates it `timeMs` in with `data` as the draft's data, and projects the result with
   `frameTransforms`. Per element id it returns `{ local, world }`: `local` is the parent-local
   `Transform` exactly as the DOM projection sets it (left/top, width/height, rotate about the
   anchor, opacity, blend; raw evaluated values); `world` is the raster placement through every
   ancestor group, composed as CSS composes it (translate, rotate about the anchor, no scaling,
   opacity product): `matrix` (CSS `matrix(a,b,c,d,e,f)` from the element's own box to raster
   pixels), clamped `width`/`height`, `corners` TL/TR/BR/BL, `anchor`, accumulated `rotation`,
   `opacity`, `blend`. Tests compare `local` against the DOM the real runtime paints after an
   editor seek to the same segment/time for every element kind, nested groups included.
   `MonitorFrame.evaluatedTransforms` is not added.

## Verification and limits

New evaluator and runtime tests cover timestamp selection, unit boundaries, internal/held
clocks, interrupted tracks/transitions, all seven field kinds, portable image rejection,
list fallback, DOM structure and three seeded replay sequences. These are logic/happy-dom
checks, not CEF, pixel, NDI, M2 or third-party evidence. The independent artifact test now
executes load/play/checkpoint on the bundled module while retaining every integrity control.

The frozen A0 contract test still demands a throwing factory. R leaves that read-only file
unchanged and requests its owner replace only that placeholder expectation. Full web gates
are blocked by that assertion; no push is permitted on this slice.

## Alternatives considered

Duplicating document types or generating per-graphic evaluator source would split playback
semantics. Fetching arbitrary image URLs would break the contained asset boundary. Neither
is used. A passing happy-dom test is not accepted as rendered-pixel evidence.

## Rollback

Revert the additive R slice to restore the A0 throwing entry. No live profile, persisted data,
engine lifecycle, program renderer, timing path, detector or tolerance changes here.
