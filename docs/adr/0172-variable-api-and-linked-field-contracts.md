# 0172. Address show variables by stable remote names and freeze linked-field contracts

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (S1-store build brief, card t_a3361889); Caleb (D-059–D-061)
- **Backfilled:** no
- **Related:** ADR 0027, 0115, 0125, 0171, 0173
- **Sources:** `s1-spec.md` §§3/5 (engineering card t_fd48b8ce), S1-store build brief t_a3361889 (wins where different), `docs/01-decisions.md`, Usopp's `UI.md` rev 5 §§2.11–2.13 and §5.6.

## Context

Companion buttons need stable addresses even when operators rename variables. S1-links and S1-ui need one request/response contract before they implement links and screens. Existing item routes already use rundown item addressing, not the spec sketch's `/shows/current/items` prefix.

## Options considered

1. **UUID-only URLs:** stable but inconvenient to author on control surfaces.
2. **Rename-derived URLs:** readable but breaks existing buttons on a display-name change.
3. **Stable editable remote names with UUID internal references:** readable controls and stable item bindings; uniqueness and reserved-route validation are required.

## Decision

Use option 3. A remote name matches `^[a-z0-9][a-z0-9-]{0,39}$` and is unique within the show. Default: lowercase ASCII alphanumerics, other runs become one hyphen, trim hyphens, cut to 40, empty becomes `variable`; collisions append `-2`, `-3`, etc., shortening the base to fit. Reserve `reset-all` (422 "That remote name is reserved."); default slugging around it starts at `reset-all-2`. Renaming a display name never changes its remote name. Only an explicit PATCH does so. Links reference UUIDs, not names.

All routes use the existing gated router and `ApiProblem`. No separate access policy or RossTalk verbs. Register routes through `utoipa_axum::routes!`, tag `variables`, and generate OpenAPI from those registrations.

| Route | Body | Success |
|---|---|---|
| GET `/api/v1/variables` | — | 200 `{rev, serverNow, variables}` |
| POST `/api/v1/variables` | `VariableDraft` (optional id/value for undo) | 201 `VariableView` |
| PATCH `/api/v1/variables/{remoteName}` | subset of settings, including order | 200 `VariableView` |
| DELETE `/api/v1/variables/{remoteName}` | — | 200 `{id, unlinked:[{itemId, fieldKey}]}` |
| POST `…/{remoteName}/set` | `{value}` | 200 `VariableView` |
| POST `…/{remoteName}/add` | `{by: i64}` | 200 `{value, clamped, variable}` |
| POST `…/{remoteName}/start`, `…/stop` | absent or `{}` | 200 `VariableView` |
| POST `…/{remoteName}/reset` | optional `{to: index}`, default 0 | 200 `VariableView` |
| POST `/api/v1/variables/reset-all` | — | 200 `{rev, serverNow, variables}` |

No-show is reserved as 409 "No show is open." The current actor always installs at least an Untitled show and has no close-show operation; that state is unreachable in this package's production and test rig. A service not yet published retains the existing starting-service response. Missing variable: 404 "No variable home-score in this show." using the supplied remote name. Type/range/validation failures are 422 with plain words and field paths; malformed JSON is 400. Non-clock start/stop/reset and non-number add are refused. Start/stop are idempotent. Reset-all stops all clocks at their first reset value and resets other types to start.

`VariableView` is persisted Variable minus `anchorUtcMs`, plus sampled string `display`. Clock views expose nullable `anchorServerUs` in engine UTC microseconds, and anchor `valueMs` (not a silently rebased current value). List/event responses carry `serverNow: Ts`. Views contain no link lists. Numbers display decimal, text as typed, Yes/No as "Yes"/"No". ADR 0173 defines clock display.

Frozen item routes use **`/api/v1/rundown/items/{itemId}`**, replacing the spec sketch's `/api/v1/shows/current/items/{itemId}`:

- PUT `…/links/{fieldKey}` with `{variableId, format?}` → committed `Change`.
- DELETE `…/links/{fieldKey}` → `Change`; future unlink keeps the resolved value typed.
- PUT `…/hidden-actions` with `{actionIds:[string]}` → `Change`.

`fieldKey` is the percent-encoded top-level schema key, decoded exactly once as UTF-8 (slash `%2F`, percent `%25`); no dotted/JSON-pointer traversal. These routes have full request/success schemas but currently return 501 `ApiProblem`, "Not implemented until linked fields (S1-links)". Deleting a linked variable similarly returns 501 "Deleting a linked variable arrives with linked fields." It does not partially delete or convert anything. S1-links replaces these refusals. *Integration note (s1/variables, 2026-12-08): ADR 0174 implements these routes and linked deletion; the 501 responses are gone from the merged code and OpenAPI. The shapes above are unchanged.*

Events share the existing ordered event revision, not the rundown revision:

- Snapshot adds `variables` and `serverNow`.
- `variableChanged`: `{id, serverNow, variable}` on changed settings/value/clock state, including follower starts/stops and clearing a deleted leader reference. No periodic clock events.
- `variableDeleted`: `{id, unlinked}`.
- `variables`: `{serverNow, variables}` after reset-all or show open. Each emitted event gets its own revision. Future item link changes use existing `show` events.

## Consequences

- Typed Rust/TS declarations, client calls, OpenAPI and handler-produced fixtures are the sibling-package contract. Explicit nullable response fields remain required keys; request fields remain optional as specified.
- Gate tests include explicit LAN add refusal/admission and loopback launch-key admission; route tests cover every endpoint, refusals, clamped add, double-press clock operations and all four 501 paths (on s1/store; after integration the link tests in `api_tests/links.rs` cover the implemented routes). Real WebSocket tests cover snapshot, follower state changes, delete, reset and show open.
- New wording comes from the brief; integration still owes Usopp's wording review. No screen or navigation design is added here.
