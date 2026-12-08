# 0164. Typed data-field authoring, bindings and custom-action input guards

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (card t_832ef315, package M5-U2)
- **Related:** PLAN §7 M5 tasks 4/5; IDEA §5.2; UI.md rev 3 §3.2; ADRs 0140, 0143, 0144, 0146, 0150, 0163

## Context

Fields use seven plain UI kinds but must preserve frozen scalar/list and GDD contracts.
A field id is stable data identity, not a label. Editing a field can invalidate bindings,
clock inputs, Update filters and set-field actions. D-060 pauses the package before the
mounted data/action controls are delivered.

## Decision

1. `web/ui/edit/fields/model.ts` authors replacements against the frozen `Document`, `Field`,
   `Property` and `CustomAction` types. No copied document format, JSON editor, system-font
   list, data-source mapping or live network client is introduced.
2. New field ids are label-derived camelCase with a collision suffix. Label edits do not
   implicitly rename an established id. An explicit id change rewrites property bindings,
   clock value/running references, Update filters and set-field actions atomically. Duplicate
   ids are refused. Removing a referenced field is refused rather than losing references.
3. Local value guards preserve scalar types and explicit typed List defaults. Choice values
   must be declared, numbers finite and bounded, colours lower-case #rrggbb and images
   declared hash assets. Image creation without a declared image is refused; a future control
   must upload an asset first. Lists are never stringified as raw JSON.
4. Binding choices derive available properties from frozen `propertyKinds`. Enum bindings
   require every Choice option to belong to the enum. List selectors require an existing
   default index; non-list bindings cannot carry an index. Property ranges are checked for
   the selected default. The Rust validator remains authoritative at Save/preview/export.
5. Custom actions are either a stable-id jump to an existing segment or a set of an existing
   field to a type-correct value. Recovery-reserved ids are refused. No public editor-seek
   action or alternate time evaluator is created.
6. `web/ui/wording/edit-panels.ts` inventories approved UI.md strings and explicitly provisional
   additional wording for Usopp. Its presence is not design approval. No mounted control is
   exported in this paused checkpoint; local typing drafts, Apply/undo wiring, Advanced
   controls and footer actions still need mount tests and review on resume.

## Verification and limits

The new model suite exercises all seven defaults and the real frozen GDD projection, unique
ids, explicit-id reference rewrites, invalid bounds/choice/image/action values, scalar versus
List bindings and enum incompatibility. It does not execute JSON Schema in TypeScript or
replace Rust validation. No existing test, fixture, shared contract or dependency changes.

Data-fields/Actions components, every compatible binding control and rendered GDD/default
export evidence remain incomplete. Coded metadata/default forms and font UI are also not
part of this checkpoint. No F5/real-window/CEF/NDI or Usopp approval claim.

## Alternatives considered

Renaming keys on every label keystroke breaks external data clients. Implicit conversion of
numbers/lists to text hides binding errors. Cascading deletion silently destroys design intent.
These are rejected. Rollback is to stop using the additive feature-branch helpers.
