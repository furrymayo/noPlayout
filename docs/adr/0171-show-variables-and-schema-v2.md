# 0171. Store show variables in schema v2, owned by the Playout actor outside rundown history

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (S1-store build brief, card t_a3361889); Caleb (D-059–D-061)
- **Backfilled:** no
- **Related:** ADR 0117, 0118, 0122, 0123, 0172, 0173; D-059, D-060, D-061
- **Sources:** `s1-spec.md` §§0–4 (engineering card t_fd48b8ce), S1-store build brief t_a3361889 (wins where different), `docs/01-decisions.md`, Usopp's `UI.md` rev 5 §§2.11–2.13 and §5.6.

## Context

D-059 makes fields static or variable-bound. D-060 authorizes S1 before M5 finishes: operator-created variables keep their values, and clocks keep running while graphics are off air. S1-store supplies storage, pure logic and contracts, not linked-field behavior or screens. Existing persistence and edit-history rules must not turn undo into a score reset or make every score change refetch the rundown.

## Options considered

1. **Put variables in rundown edits/history:** reuses edit operations but undo could restore stale scores and each score press would change the rundown revision.
2. **Separate variable actor and file:** separates concerns but introduces ordering races between a variable operation and TAKE and another persistence lifecycle.
3. **Pure store owned by the existing Playout actor, saved with the show:** one serialized owner for future TAKE/link resolution; variable persistence deliberately bypasses rundown history.

## Decision

Use option 3. `noplayout-datasource` holds the typed model, validation, transactional operations, clocks, formats and inverses. It performs no I/O and reads neither clock nor random identities: callers supply timestamps and generated UUIDv7 values. Transports remain later work. The Playout actor installs a `VariableStore` when it starts/opens a show; clock carry-on is ADR 0173. Opening another show replaces the store and emits its complete variable list.

Schema **2** adds required `variables` after `takeIdKeys`. Array order is display order: no persisted `order`. Each item requires `links: {fieldKey: {variableId, format}}` and `hiddenActions: [string]`. Links require a nonempty key, an existing show variable and a known format id; hidden action ids must be nonempty and unique. This is structural validation only; field compatibility, effective values and action visibility belong to S1-links.

On read, a version-1 document receives only these new fields (empty arrays/objects), then passes the same strict old-field/unknown-field checks and normal validation as v2. Migration never repairs malformed v1 data. Missing/zero versions remain refused. Versions above 2 are refused at `schemaVersion`: "This show was saved by a newer noPlayout." The next save writes v2; main's v1 rule (`schemaVersion != 1`) refuses that file. The committed M4-shaped v1 fixture remains unchanged.

Persisted variables are strict camelCase JSON with UUIDv7 identity and the four tagged types Number, Text, Yes/No and Clock. Limits have one validation home:

- At most 200 variables; trimmed names 1–60 characters, unique ignoring case; optional sub-label at most 60 characters. Stable, unique remote names follow ADR 0172.
- Number uses i64 start/value, nullable min/max, at most eight nonzero steps. Start/value must fit; min cannot exceed max. A settings change clamps the current value but refuses an out-of-range start. `/set` refuses out-of-range values; `/add` saturates/clamps and reports whether clamped.
- Text start/value/each quick value are at most 1024 bytes; at most 12 quick values. Yes/No values are booleans.
- Clock has 1–8 reset values, each 0–359999000 ms; countdown value is nonnegative; running iff its saved wall anchor is non-null. Follower rules are ADR 0173.
- A type change is refused if any item links the variable ("Make a new variable instead"); otherwise the new value becomes the new type's start value. Failed staged operations leave the store unchanged.

`Rundown::store_variables` validates and replaces the saved list only when changed. It adds no journal entry and does not bump the show revision. Rundown inverse snapshots strip variables; undo/redo carry the current variables across restoration, just like current `onAir`. Variable operations emit variable events, never `show` events.

Variable changes mark the existing autosave dirty flag: 1 s debounce and the ADR 0116 atomic-write path. Dirty is independent of show revision and survives an in-flight save, so a variable-only change is saved even if the revision never moves. Running anchors change only on operations/carry-on, never on ticks. No per-tick writes.

## Consequences

- One owner serializes variables and rundown operations without changing the renderer, host bus or timing path. UI/linked-field packages consume the frozen ADR 0172 contracts.
- New v2 saves cannot be opened by v1 builds. Roll back code only with a retained original v1 show or accept that v2 shows remain refused; never mislabel a v2 file as v1.
- Duplicate/paste's future treatment of bindings and hidden actions stays S1-links; storage does not implement link resolution or live sends.
- Tests cover all types, running/follower clocks, v1 migration, v1/v3 refusal, structural link validation, variable-only autosave and undo preserving scores.
