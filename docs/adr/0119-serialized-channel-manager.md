# 0119. Serialized channel lifecycle and startup from ChannelSpec

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (card t_ed1f3146, M4-C0)
- **Related:** PLAN §2.1, §2.10.1, §2.11 (Other persistence), §2.13.3, §4.2, §7 M4; ADR 0062, 0079, 0090, 0091, 0106, 0107, 0108, 0120; D-027, D-033, D-041

## Context

M2 boots channel 1 from environment variables. M4 needs independent channel lifecycle steps for the
settings transaction without moving timing-sensitive renderer, output clock, or per-frame code.
The settings package is developed separately; its transaction seam must not acquire a second owner.

## Decision

1. `channels::ChannelManager` is an mpsc actor. It owns a sorted running set of `ChannelSpec`s,
   each with a supervisor task. The supervisor owns one output and active/warm-standby renderers;
   the manager owns the bus registration, health scope, monitor listener and slot-clock lifetime.
   Commands execute serially, including their asynchronous completion. Cancelling a caller after
   enqueue does not cancel the operation. Dropping the last manager handle drains queued work and
   shuts down all owned bus actors, including journals retained after failed undo. Ownership is
   tracked separately from the running set; unrelated externally registered actors are untouched.
   There is no per-frame work in the manager. Only lifecycle operations (add, remove, release,
   reconfigure, restart, count, specs, shutdown) queue on the actor. Dev-control faults,
   superseded-incarnation kills and output control messages (`NdiCheckAgain`) go straight to the
   channel's supervisor task through a shared id → sender map the actor updates whenever a
   supervisor starts or stops, so a restart of one channel waiting on a child's Hello never
   delays a fault or kill for another. An absent channel (or a gone task) answers the plain
   "not running" error; a superseded kill for an absent channel is a no-op with a debug log.
2. `add` validates resources, registers a new bus actor (or reuses an owned retained one), starts
   the monitor/output, waits for output Hello, sets the slot clock,
   configures output and starts the active then standby renderer through `children::launch`.
   Success means both renderer launches succeeded; it does not wait for receivers or page sync.
   A failed initial add removes its registrations and shuts down every launched child. A failed
   retry on an owned retained actor keeps its state/journal and clears its now-unavailable clock.
   An existing external bus registration is refused before acquiring process resources.
3. `remove` refuses the last running channel, unless that channel is held by a settings
   transaction: the settings actor is the only channel-set writer, and the hold marks its own
   undo of a first add (a startup transaction whose later step failed), after which startup
   falls back to last-good/defaults. Otherwise it disposes graphics with a cut, shuts
   down renderers and output, retires the bus actor and drops health/monitor registrations.
   Retained bus handles stop working and the removed WebSocket route returns 404. Slow monitor
   clients are closed even if they never return a credit. Other channels are untouched.
4. `restart` keeps the same host-bus actor, state, instance identities, journal and on-air log;
   only process/monitor/health resources are replaced. New renderers get the normal cold snapshot
   replay. Unanswered old-authority actions receive the existing lost-renderer result (ADR 0062),
   not a new instance or journal rewrite. Failure tries the old spec before returning an error;
   failed undo leaves no advertised running spec and no slot clock, with the owned bus journal
   retained for recovery by `add`. Shutdown retires the actor even if recovery was never retried.
5. `reconfigure_output` completes at the correlated configure acknowledgement (ADR 0120). Only
   an accepted config becomes the supervisor's respawn config and the manager's running spec.
   A failed apply verifies restoration of the previous config. Failed restoration retires the
   channel processes and removes the running spec rather than inventing a successful rollback.
   `onair_count` excludes cue-only instances; `specs` returns the running set in slot-id order.
6. Health has exact renderer/output/standby/supervisor scopes in each `channels[]` entry.
   Legacy top-level process and recovery fields remain channel 1 only. Display names follow specs.
   Each renderer uses the existing channel/slot CEF cache and ring registry. Monitor listeners are
   separate per channel, reused across K5/K6 output respawns and retired on channel removal.
7. Until settings integration, one `specs_from_env` function creates the startup set. Channel 1 is
   Main, using the existing M2 NDI/rate parser, defaults, aliases and warnings. Dev/test-only
   `NOPLAYOUT_CHANNELS=1..4` adds Channel N with NDI Fill + Alpha, unshaped, and source
   `NOPLAYOUT Channel N`; invalid counts warn and use one channel. Normal channel-1 argv and
   kit-grepped log strings stay unchanged. A different spec rate is explicit in output argv and
   survives K5/K6 respawns. The on-air file remains the existing dev-show file pending playout.
8. Resource guards reject invalid slots, layers, source names, zero/oversized frame dimensions
   and unusable clock rates before launch. The settings edge retains the eight-format product
   table; the manager does not duplicate it. The launch guard admits dev/test formats within
   the current UHD allocation envelope and 1–240 fps. No dependency or extra process is added.
9. The standalone supervisor retains M2's cold retry after initial active-renderer failure;
   the manager uses a checked startup completion instead of treating that retry as a successful
   settings step. Recovery detectors, K1–K6 rules, pump guard, lead and frame pacing are unchanged.
10. `ChannelOpError` is settings-facing copy (UI.md §4.1): channel, operation and a plain cause,
    never executable/data paths, exit codes or raw OS/protocol text. A channel with no running
    spec is named `Channel {id}`; a running one by its display name. Every error also carries a
    `kind` set where it is built (`NotRunning`, `Invalid`, `Conflict`, `NeedsRestart`, `Failed`,
    `Stopped`) for round 2's status mapping; the settings adapter passes the message through
    unchanged. Refusals (`Invalid`, `Conflict`, `NeedsRestart`) log at info and `NotRunning` at
    warn; only `Failed` and `Stopped` are error-level events. Child launch errors stay
    typed through checked active/standby startup; program-open errors distinguish unavailable
    channel, picture-buffer record I/O and renderer disconnect before configuration. These
    boundaries select plain reasons (including typed I/O causes), not regex path removal.
    Diagnostic Display text and legacy supervisor logs remain intact; tracing records launch
    details and picture-buffer registry errors separately. Failed restart undo composes only
    plain causes for both attempts. The standalone supervisor's String API and cold retry stay
    unchanged.

## Consequences

- Two channels need two output processes and four renderer processes, not a third replica (D-041).
- The real-process test is ignored by default and run explicitly after building the host, output
  and renderer bundle. It checks both health entries, six distinct child pids and two channel-2
  monitor JPEGs. It is functional evidence, not the required M2-mini Aqua S7a merge gate (D-027).
- TODO(M4-A): parent integration implements `settings::resources::ChannelOps`, including its
  synchronous `snapshot`/`onair_count` and hold/release semantics. C0 defines no competing trait.
  Snapshot/hold transaction integration and the settings startup source remain explicit seams.
- The parallel M2 format-parser/first-air launch-profile fix must be integrated by the parent;
  this branch neither cherry-picks it nor changes the renderer's timing profile.

## Alternatives considered

- A mutex around process operations: cancellation can interrupt a half-applied step and leak
  resources. The actor owns the operation after enqueue and serializes the rollback as well.
- Replacing the bus on restart: loses the state/journal that the cold path must replay.
- Treating enqueue/Hello as output reconfiguration success: cannot prove sender setup completed.
