# 0173. Run clock variables on engine server time, persist anchors and carry on across reopen

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-08
- **Deciders:** franky (S1-store build brief, card t_a3361889); Caleb (D-060/D-061); Usopp (rev 5 Q5(a))
- **Backfilled:** no
- **Related:** ADR 0047, 0171, 0172; ADR 0144 §8 (M5 branches, future seam)
- **Sources:** `s1-spec.md` §4/§7 (engineering card t_fd48b8ce), S1-store build brief t_a3361889 (wins where different), `docs/01-decisions.md` D-059–D-061, Usopp's `UI.md` rev 5 §§2.11/2.12/5.6.

## Context

A clock belongs to the show, not the graphic currently on air. OUT/TAKE must not reset it. Wall-clock steps must not change live elapsed-time arithmetic. The engine already supplies `Ts.utc_us` from UTC-at-start advanced by its monotonic clock (ADR 0047). Clients need anchors, not a tick event stream.

## Options considered

1. **Clock state in the page:** duplicates it per graphic and loses continuity over OUT/recovery.
2. **Read system wall time each tick:** easy persistence but vulnerable to time adjustments while running.
3. **Engine server-time arithmetic with wall anchors only for carry-on:** stable live behavior, explicit restart risk, no per-tick persistence.

## Decision

Use option 3. The pure `Clock` uses exact integer microseconds internally (wide intermediate arithmetic, saturated to the i64-ms range). Runtime `anchorServerUs` is in **microseconds**, matching engine `Ts.utc_us`, not the spec sketch's `anchorServerNs`. Persisted `valueMs` is the value at `anchorUtcMs` in whole milliseconds, truncated toward zero. The runtime retains sub-ms precision across stop/start; display rounding never mutates state.

A running down-clock subtracts elapsed server microseconds and clamps at 0; an up-clock adds elapsed time with i64-range saturation. `start` is idempotent and never rebases an already running clock. A countdown at 0 cannot start. `stop` freezes at its own operation timestamp. Set/reset replace the value and keep run/stop; running changes re-anchor at that operation timestamp, except a countdown set/reset to 0 stops. Reset values contain 1–8 whole-ms values from 0 through 99:59:59; index 0 is the start value. Reset-all stops every clock at that first value.

The actor arms one timer for the earliest `next_zero_server_us()` among running countdowns, recomputed after changes and carry-on. On firing it applies all due zero transitions and rearms. `reach_zero` uses the exact computed zero instant, not the timer's late fire time; it stops once at precisely 0 and emits a state change. A count-up has no zero deadline. There are no periodic variable events or autosaves.

One presentation function serves API display and linked-field format helpers:

- Countdown rounds **up**, count-up **down**, to seconds, or tenths under a minute.
- Countdown selects tenths at ≤59900 ms; count-up at <60000 ms. Thus 59950 ms countdown shows `1:00`, 463200 ms shows `7:44`, 42310 ms shows `42.4`, and 1 ms shows `0.1`. At 0: `0.0` with tenths, `0:00` without.
- Seconds form is `M:SS`, unpadded arbitrary minutes (`125:00`); tenths form is `S.t`, never a leading `0:`. Other clock formats share the same direction-dependent rounding.
- Inverse time strings accept trimmed `M:SS`, `M:SS.t`, `S`, `S.t` (seconds 00–59 after a colon, at most one fractional digit). JSON numbers are seconds, converted from their decimal spelling without binary multiply drift, truncated to whole milliseconds; `{ms: i64}` is explicit milliseconds. Bad time input says "Type a time like 7:43 or 42.3."

Followers have one level. A target must be a clock following nothing; no self-reference, cycles or chains. Invalid settings say "A clock can follow only a clock that follows nothing." Leader start starts each stopped follower at the same timestamp unless it is a countdown at 0; leader stop stops every running follower at that same timestamp. Leader set/reset and follower operations do not propagate. A follower reaching 0 stops only itself. Followers retain independent API start/stop. Deleting a leader clears each follower's reference and emits a change for each.

On restart/show reopen, `from_persisted(saved, wall_utc_ms, server_us)` advances a saved running value by `max(0, wall_now - anchorUtcMs)`. Expired countdowns load stopped at 0; others stay running, re-anchored at the supplied server/wall pair. Negative wall elapsed counts as 0. **Risk:** wall time stepping forward across downtime can expire a countdown early; a backward step contributes no elapsed time. No monotonic clock survives process/machine downtime, so this is an explicit carry-on tradeoff, not live wall-time scheduling. No tick rewrites `to_persisted()`; only anchor-changing operations/carry-on do.

## Consequences

- OUT/TAKE and graphic recovery cannot stop a show clock. This package does not resolve or send linked field data; S1-links owns its display-boundary updates.
- **M5 seam (ADR 0144 §8 on the M5 branches):** a later `clock state` format can bind running + value-at-server-timestamp instead of formatted display text without changing this store. It is not added to S1's frozen format ids.
- Unit/seeded property tests cover display direction, format/inverse round trips, saturation, idempotence, exact zero, one-level followers and carry-on (both directions, expired and backward wall time). Actor tests cover one-shot zero scheduling, no per-tick events and reopening a running show clock.
