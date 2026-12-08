# 0143. Designed graphic document v1 and shared validation contracts

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package A0)
- **Related:** PLAN §7 M5 tasks 1, 3–5; IDEA §5.2; UI.md §3.1–3.4; ADRs 0020, 0060, 0116, 0140, 0144, 0146, 0147

## Context

The runtime, engine and Edit UI are parallel packages. Their document, field kinds, property
names, hierarchy and animation semantics must not be independently invented. A show document
is not a design document; the existing library holds immutable OGraf package snapshots.

## Decision

1. A Designed document is strict JSON with `formatVersion: 1`. Its schema is
   `schemas/designed-graphic-v1.schema.json`; Rust contracts/semantic validation live in
   `noplayout_core::designed::document`, and the one TypeScript model imported by UI and runtime
   is `web/shared/designed.ts`. Unknown members and unsupported versions are refused, never
   silently discarded or downgraded. V1 has no fictional v0 migration. Future migrations are
   ordered forward-only steps: back up the original bytes, migrate in memory, validate the
   current schema, then atomically publish. A newer document is never overwritten.
2. One stable graphic id and name, raster width/height and rational frame rate describe the
   graphic. A flat ordered element array contains Rectangle, Text, Image, Clock and Group.
   Each stable element id occurs once; `parentId` may name only a Group. Parent cycles,
   missing parents, invalid property/binding/track references and duplicate ids are errors.
   Coordinates are local to the parent; sibling array order is back-to-front. Reparenting in
   the UI preserves world position by transforming coordinates; it is one undo transaction.
3. Common properties are X/Y/W/H, opacity, rotation, exact normalized anchor and blend mode.
   Rectangle adds solid/linear-gradient fill, border and corner radius. Text adds content,
   font hash/family, size/weight/tracking/alignment, shrink-to-fit and overflow. Image adds
   asset hash and contain/cover/stretch fit. Clock includes text styling, count direction,
   M:SS/SS.t, internal/data source, initial milliseconds and running state, with optional
   value/running field references. Group masks use local bounds (none/rectangle/ellipse),
   applied to all children; a masked child is not a new clip scene or an external SVG URL.
   Geometry, border/radius/fontSize/tracking use local raster CSS pixels; rotation and linear
   gradient angle use CSS degrees (positive clockwise; gradient0 points up,90 right).
   X/Y locate the unrotated top-left; rotate about normalized anchor×local bounds. Opacity
   is[0,1], colour is lower-case sRGB #rrggbb, fontWeight is CSS1–1000, time is milliseconds.
   Image fit is centered contain/cover/stretch with transparent uncovered pixels. Group W/H
   defines local/mask bounds, not an implicit scale of descendant coordinates. A UI resize
   that scales children must author those changed descendant transforms in its transaction,
   never rely on an undocumented renderer-only scale. The exhaustive contract types define serialized spelling; builders do not infer it from
   UI labels. Properties not meaningful to that element are refused rather than ignored.
4. Editor settings hold reference image/still, zoom/grid/safe-guide preferences and per-element
   hidden/locked state. Eye means hide in editor, NOT hide on air. Lock means no canvas/tree
   manipulation, NOT unbind data or suppress animation. Reference opacity is fixed at 50%.
   Neither the reference bytes nor editor-only state enters the exported playback document.
   Reimport restores the design, not somebody else's editor overlays.
5. Field ids are stable keys, distinct from display labels. Seven kinds map to the vendored
   GDD schema as follows (no invented `number`, `boolean` or `list` GDD extension names):

   | UI kind | JSON Schema | GDD annotation |
   |---|---|---|
   | Text | string | `single-line` or `multi-line` |
   | Number | number | none required |
   | Yes/No | boolean | none required |
   | Colour | string, exact lower-case hex pattern | `color-rrggbb` |
   | Image | string | `file-path/image-path` |
   | Choice | string enum, labels keyed by value | `select`, `gddOptions.labels` |
   | List | array with typed items | item annotation, no array-specific invented type |

   Every field has a type-correct default. Required, numeric bounds and choices are explicit.
   Binding maps a compatible element property to a field, optionally selecting a typed List
   item. A saved binding index must exist in that List's default. If a live list becomes
   shorter, use the value at that SAME index in the validated default, never an exception,
   first-item substitution or implicit object-to-string. A List can drive text/image/number through a typed selector;
   arbitrary JSON is never displayed. Invalid type combinations are refused at save, preview
   load and export; no three competing validators with different meanings.
6. In is step0, Step1…n are steps1…n, Out is not a step. Exactly one In first and one Out last
   are mandatory; `stepCount = 1 + number of Step segments`. Segment ids survive rename and
   reorder; visible Step labels derive from order. Tracks name element/property and bounded,
   strictly increasing keyframe times. Easing is Linear, Ease out, Ease in-out, Snap or an
   explicit cubic-bezier (x controls in [0,1], finite y controls). Discrete properties require
   Snap. Update transitions have their own duration/tracks and trigger field, not a hidden
   play step. Custom actions have a stable id/name and either jump to a segment or set a
   type-correct field value; `v_noplayout_*` ids are reserved for recovery. Update segmentId
   is an applicability filter on the current segment, not a jump target.
7. Asset/font identities are SHA-256 lower-case64 hashes of full bytes. Portable package paths
   are derived by the engine from hash plus validated extension, never a user path. Uploaded
   bytes are checked against their claimed hash; names are metadata only. Fonts retain their
   licence notice. The complete contract fixture is
   `fixtures/designed/contract-example/document.json`; it is not claimed as an editor-built
   F1–F7 export or proof that its referenced assets can already render.
8. Storage is rooted at existing `paths::data_dir()` (`directories::ProjectDirs`, or the
   explicit test override): `designed/<graphic-id>/document.json`, `document.last-good.json`,
   `assets/<sha256>.<extension>`, `fonts/<sha256>.<extension>`, and backed-up old document versions.
   One engine-owned document actor serializes revisioned saves. It uses `settings::fs::atomic_write`
   (same-directory temporary file, sync, rename; Windows write-through path) rather than a
   second ad-hoc writer. Immutable exported versions remain `library/<package-sha256>/`, the
   ACTUAL current library layout (not PLAN's older illustrative id/hash12 layout).
9. Own-export recognition requires the manifest's `v_noplayout.designed` marker with document
   version, relative document filename and document content hash, PLUS a schema-valid sidecar
   `noplayout.designed.json` whose graphic id and hash match. A marker alone is not authority.
   The portable sidecar contains the sanitized playback design, no reference image or local
   editor metadata. Missing/unknown/mismatched sidecar imports safely as Coded with a warning;
   never execute a newer document as an older one. New/duplicate graphics get new stable ids;
   ordinary save and own-export reimport retain identity and publish a new immutable version.
10. Resource limits are validation rules, not performance-test tolerances: document input at
    most4MiB;1024elements,256fields,128segments,256actions,256assets,128fonts;
    4096keyframes per track and65536total; parent depth32; raster dimensions at most8192 and
    total pixels16,777,216; ids128chars/names256chars, text65536chars, durations86,400,000ms.
    Bound input and schema collections before graph/semantic walking. E imposes additional
    decoded-image/font/upload/capture limits; no valid document implies unlimited allocation.

## Verification and consequences

A0 tests one full JSON fixture through schema validation, strict Rust serde and TS contracts,
round trips, version refusal, bad hierarchy, reference/type/easing/keyframe/hash cases. Rust
owns server-side validation. TypeScript types are compile-time contracts, not a substitute
for validating an HTTP request. The runtime and UI import the same TS module. Cross-language
fixtures and a route contract parity test are required before the contracts are frozen.

No document store, autosave, field editor, export generator or actual renderer is implemented
by this ADR/package. E and U deliver them; runtime evaluation is R. No new dependency is added.

## Alternatives considered

A free-form property bag permits UI/runtime disagreement. Nested children duplicate z-order
and parent identity. Saving into immutable library directories can mutate air. Dropping
unknown fields while reading a newer document silently destroys designs. These are rejected.
