# 0157. Read-only link impact for Designed drafts and engine mounting of the editor routes

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky (card t_832ef315, package E; D2 of the 2026-12-13 round)
- **Related:** ADRs 0143, 0150, 0155, 0174; UI.md rev 5.1 §3.6; `briefs/usopp-link-warning.md`

## Context

A designer who changes a field on a Designed graphic can silently stop a rundown item's linked
field from resolving (UI.md §3.6). The Edit shell needs to know, before Save, which links on the
open show use this graphic and which ones the draft would stop, so U2 can show the tag, the
inline note and the W6 confirm. The rules that decide whether a link resolves already live in
S1's engine code (`playout::effective`, `noplayout_datasource::format`); a second copy in the
editor would drift (ADR 0174).

ADR 0155 left the editor document routes unmounted in the engine binary.

## Decision

1. One route, machine data only: `POST /api/v1/editor/documents/{id}/link-impact` with body
   `LinkImpactRequest { draft: Document }` (strict, unknown keys refused) answers
   `LinkImpact { showId, uses: LinkedUse[], breaks: BrokenUse[] }`. `LinkedUse` carries the
   rundown item id, item name, take id, field id and SAVED label, variable id, name and type,
   the stored `LinkFormat` and whether the link resolves against the saved version. `BrokenUse`
   is a `LinkedUse` plus `control: "id" | "kind" | "choices" | "deleted"`, a short machine
   `detail` (new id, stored format wire name, the variable's current value, or empty) and the
   draft field's kind. No sentence is produced on the engine side; U2 owns W1–W7.
2. The decision is S1's, read-only. `editor::links::inspect` runs `fields_from_schema` over both
   `Document::gdd_schema()` projections and asks `format::formats` and `format::format_value`
   whether the link still yields a value. `playout::effective` becomes `pub(crate)` for that
   call; nothing in it changes. Clocks are judged without their live value (a clock never fails
   on its value), so the result does not depend on the moment of the check.
3. Only new breaks are breaks: a link that does not resolve with the saved version (missing
   variable, List field, already incompatible) is listed with `resolves: false` and never
   reported as a break of this draft. Health already warns for those.
4. Codes follow UI.md §3.6.1: a saved field missing from the draft is `id` when exactly one new
   draft field has the same label and kind (an Advanced id edit changes nothing else), otherwise
   `deleted`; a field whose kind changed so the stored format leaves the engine table is `kind`
   (`detail` = format wire name); same kind but the variable's current value matches no choice
   by value or label is `choices` (`detail` = that value). Label, default, required, min, max
   and multiline changes never break.
5. Scope is the open show only (W7 is U2's). The graphic is matched through the library: items
   whose `graphic.id` is a library entry whose manifest id equals the document id. No show, no
   playout service or no library gives empty lists, not an error. Validation of the draft
   fails the request with the editor's 422 problem; an unknown document is 404.
6. Engine mounting. `ApiState` gains `editor: Option<EditorHandle>`. Startup opens the ADR 0155
   store under `<data>/editor`; failure logs and disables the editor routes, never playout.
   `api_v1::router` merges the ADR 0155 document router and this route when the handle exists;
   both ride the existing user gate, body buffering and the one OpenAPI document. The HTTP test
   rig does the same, so the committed OpenAPI fixture (and the UI route guard) now carries the
   editor paths. The OpenAPI document therefore varies with editor availability (a health-only
   server or a store that failed to open advertises no `/editor/*` paths), exactly as it already
   varies with the library; franky accepted this (round 2, Q2 (a)). Clients key off the paths
   they find, not off a fixed list.

## Verification and rollback

Pure tests over the contract example plus scorebug fields cover every §3.6.1 row (id, delete
with and without a rename candidate, kind changes in and out of the table, List, choices by
value and by label, label/default/required/bounds, already-broken and gone-variable links, no
show). Route tests over the real router publish a Designed document through the library, add
it to the rundown, link it through the real link routes, and check the body shape, the 404/422
problems and that an unlink is reflected immediately.

Rollback: remove the route, the `editor` field and the startup open; `playout::effective`
visibility returns to private. No show, library or on-air behaviour changes.

## Alternatives considered

A UI-side reimplementation of the format table would drift from the engine (ADR 0174). Sending
the whole rundown to the UI leaks the show into the editor seam and still needs the table.
Mounting the editor router on its own listener or token contradicts ADR 0150.
