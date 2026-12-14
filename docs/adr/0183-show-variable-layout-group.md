# 0183. Show variables carry a layout group (Game, Home, Away); list order stays the display order

- **Status:** accepted 2026-12-14 (Caleb "merge 33", D-067). Was: proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-14
- **Deciders:** franky, card t_56c70035; Caleb approves the PR; Usopp owns the remote page's look (M3-R)
- **Amends:** ADR 0171 (show variables, schema v2)
- **Related:** D-066 (3), D-062 (M3-R), ADR 0172 (variable API), PLAN §7 M3-R; Robin
  `2026-12-14-vizrt-trio-webinar-fit` P5 (Viz Arc's scorebug panel as the comparable)

## Context

The M3-R tablet remote shows variable buttons and the clock. A scorebug's variables come in mirrored pairs (Home score /
Away score, Home fouls / Away fouls, timeouts, bonus). Comparable controllers lay those out as a game block plus two team
panels side by side. Without any metadata the remote either shows one flat list or needs a hand-built page per show.

ADR 0171 stores variables as an ordered array in the show (schema v2); **array order is display order**, with no
persisted `order` field, and ADR 0172's `PATCH /api/v1/variables/{remoteName}` already changes it. So the missing piece is
only which block a variable belongs to.

## Options considered

1. **No metadata; Usopp's page lays out a flat list.** Simple, but mirrored panels would depend on naming conventions.
2. **A free-form layout per show** (grid positions per variable). Powerful, but it is a page editor; out of scope.
3. **One `group` per variable: Game, Home or Away; list order inside each group.** (Chosen.)
4. **Group plus a separate per-group `order` field.** Duplicates ADR 0171's order and needs reconciling rules. Rejected.

## Decision (proposed)

Option 3.

- Each Show variable gets `group`: `"game" | "home" | "away"`, default `"game"`. Unknown values are refused (400, field
  named) on create and PATCH, like any other invalid setting.
- Order within a group is the variable's position in the show's variable list (ADR 0171, unchanged). Within Home and
  Away, the n-th variable of one group is laid out opposite the n-th of the other; a group with more entries leaves
  gaps opposite. The engine sends the list and groups; layout is the page's job.
- Schema: the next show schema version adds `group` to each variable; migration puts every existing variable in
  `"game"`; the usual refusal rule for newer versions applies (ADR 0171). If another milestone takes the next version
  first, this field rides in whichever version M3-R ships with.
- API and events: `VariableView` gains `group`; create and PATCH accept it; `variableChanged` carries it. The OpenAPI
  document and wire fixtures change with it.
- UI: the desk's variable settings get a group picker, and the remote lays out by group; both are to Usopp's mockups.
- Group names are layout roles, not team names: the team names shown come from variables (or later from rosters, M4.6).

## Consequences

- M3-R package B adds the field, migration, API and events; package C uses it on the page and in the desk's variable
  settings. A small increase to M3-R, no new milestone.
- Shows saved before M3-R open with everything in Game, which renders as the flat list Option 1 would give.
- Later M4.6 entity data (teams, players) does not replace this: groups lay out show variables; rosters feed fields.
