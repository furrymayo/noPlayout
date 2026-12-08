# 0115. Settings v1, resource plans and the revisioned control API

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-05
- **Deciders:** franky (M4 package A, card t_5257ea50; integrating card t_d0d66944)
- **Related:** PLAN §2.6, §2.11–2.12, §7 M4 task 1; E-020/E-034/E-050/E-054; ADR 0108; D-001/D-007/D-009/D-010/D-031/D-035/D-045; approved UI.md §0.6, §1.2–1.5, §2.6, §4–4.1

## Context

Settings describe both preferences and resources that can fail to start. Parsing a file is not proof
that its channels or listener work. Concurrent UI and remote writes also need one conflict rule.
The document shape and API decisions below were fixed in the package-A brief, not delegated to
individual resource implementations. The filesystem/crash contract is recorded separately in ADR 0116.

## Decision

### Document and validation

`settings::Settings` is schema version 1, camelCase JSON, with `server`, `channels`, `hotkeys`, `ui`,
`diagnostics`, `rosstalk`, and opaque `sourceConnections`. Objects refuse unknown fields except the
explicit action-keyed bindings map and opaque connections. Edge parsing reports JSON-pointer field
errors without reflecting parser diagnostics or token values. Typed validation is shared by startup
and writes. The only settings-to-engine mapping is `to_channel_specs`, using ADR 0108's format table,
slot ids, layer limits, `ChannelSpec` and change classifier.

A clean profile has one Main channel in the first product format, ten layers, NDI on in Fill+Alpha,
web off. A null NDI source name follows channel renames using the product prefix (D-001); a null
fill type uses `NdiLayout::default_fill_type()` (D-010/D-045). Effective sender names, including the
Separate-mode suffixes, are checked case-insensitively across enabled channels. Channel display
names are trimmed for engine use and checked for case-insensitive uniqueness. Web enablement is
refused at the server until M3; there is no user-facing placeholder feature.

Bindings use canonical modifier order and KeyboardEvent code names. Defaults and conflict wording
follow UI.md. Take-ID entry keys are reserved; the documented Ctrl+Enter send-pending binding stays
valid. Ctrl+Space and Ctrl+Shift+Space are fixed typing-safe alternates, not editable bindings.
`layout: numpad` is retained, but this package does not settle the open numpad UI mapping. Show
Take-ID keys remain in the show document, not computer settings. Connections round-trip unchanged
until M4.5; no transports are started by this package.

### One owner and the API

`SettingsStore::open(dir, fs, resources)` starts one serialized actor, returning a handle and
`StartupReport`. Synchronous filesystem work runs on its blocking worker, not on an async control
handler. A cancelled HTTP caller does not cancel an already-enqueued transaction. Revisions are
u64 values initialized with a fresh 52-bit epoch on open, incremented only on commit; the epoch
prevents a surviving client's previous-run ETag matching accidentally and stays exact in JavaScript.

`settings::routes(handle)` is a router fragment:

- GET `/api/v1/settings`: `{document, rev, status}` and a quoted ETag.
- PUT with a quoted `If-Match`: 200 `{rev,warnings}`; 409 stale revision or held newer document;
  422 `{errors}` for invalid input; 428 `{restartNeeded}` for affected on-air channels unless
  `confirmRestart=1`: a restart of a channel with graphics on air, and the removal of one (same
  flag, same field; the removal's message names the channel and says its graphics go off air).
  **Amended 2026-12-07 (D-054 (b), supersedes R1-9):** the removal of a channel with graphics on
  air applies at once with no 428 and no confirm flag ("trust the operator"; TAKE and CLEAR never
  prompt either); only a format/mode restart of an on-air channel keeps the 428;
  503 `{step,message}` after a pre-commit failure, or `{degraded}` after failed
  restoration. Missing/malformed `If-Match` is 428 without pretending it was a restart refusal.
- POST `/api/v1/settings/reapply`: retry the saved document from the actual running resource set,
  with restart confirmation implicit in that explicit recovery action. With nothing to do (empty
  plan, no degraded step, no warning) it returns the current revision and writes nothing, so a
  UI autosave in flight keeps its ETag.
- POST `/api/v1/settings/replace-newer` with `If-Match`: durably back up the held original first,
  then transactionally write the effective supported document. A failed replacement keeps the hold.

Errors are RFC 7807 (`application/problem+json`), not raw filesystem/parser errors; titles are
plain ("Access token needed" 401, "Not allowed" 403, "Settings changed" 409, "Check your
settings" 422, "Restart confirmation needed" 428, else "Couldn't apply settings"). Status exposes
load source, rejected files/reasons/time, migration provenance, the newer-version hold, degraded
steps with both errors, and directory-sync/last-good warnings. UI outcome text follows UI.md §4.1.
A broadcast `SettingsEvent {rev}` is emitted at each commit; package D forwards it to the events
socket. `degraded()` is the Health seam for package E.

### Resource leases

`SettingsResources` exposes the actual running set separately from the saved document. Its pure
plan orders listener changes, channel removals, channel add/reconfigure/restart steps in slot order,
then RossTalk. When the removals alone would leave no channel running (a document that swaps the
only channel's slot), the channel add/reconfigure/restart steps go first and the removals after
them; slot ids are "1"–"4", so the running set never exceeds four meanwhile. The new channel runs
next to the old one for that moment, so it needs its own names. Preferences have no runtime
resource. `ChannelSpec::change_to` is the one classifier;
metadata-only display renames with an explicit unchanged source name require no resource step.

`EngineResources` supplies the real HTTP adapter and delegates channels/RossTalk through
`ChannelOps`/`RossTalkOps`. Successful operations return owned undo leases. Channel hold/release
pins replaceable old resources where the OS allows it. Rollback runs in reverse; commit releases
the held old resources. A failed operation must restore its prior resource if possible and report
the actual running set if that restoration fails. The actor detects such a partially failed step,
as well as failed explicit undos, and never labels either as "nothing changed". A later PUT plans
from the actual set; successful Apply/Reapply clears degraded status. Adapters must return plain
resource/action errors, not credentials or stack traces.

### Rebinding and access control

`http::RebindableServer` is alongside the unchanged legacy `bind`/`serve` functions. Its publisher
installs the merged router exactly once after settings startup: sockets can be acquired before the
handle exists, but do not serve incomplete routes. The new port is acquired before releasing the
old port; rollback closes the candidate and retains the old listener. After commit the old port
stays available for two seconds. Existing requests are separate axum connection tasks.

Anyone/LAN bind the IPv4 wildcard; localhost acquires both IPv4 and IPv6 loopback listeners as one
set. On a host without IPv6 (`AddrNotAvailable` or `Unsupported` on `::1`) the scope still binds
on IPv4 loopback alone with a logged warning; any other `::1` failure, or an IPv4 failure, fails
the set. LAN permits RFC1918, unique-local IPv6, link-local and loopback peers, including mapped
IPv4, not public/unspecified/multicast addresses. Scope/token middleware wraps the whole merged
router. User routes accept an optional Bearer token or `token` query parameter, otherwise 401.
The gate also knows the per-launch UI token: from a loopback peer only, `x-noplayout-token` or
`?token=` equal to that token satisfies the access-token check, so the app (which discovers the
engine through the instance lock and cannot read the document's token) and the browser monitor
WebSocket (one `token` query key, ADR 0093) work with a user token set. A LAN peer presenting the
launch token is refused. Internal control and host-protocol routes retain their independent
loopback/launch-authority checks; a user token never grants shutdown authority or any
`/api/v1/internal/*` route, and the monitor route still applies its own launch-token check after
the gate. Every non-loopback state-changing request logs its source and method, never its body,
query string, or token. The existing legacy output-control handlers retain their stricter
launch-token checks until integration deliberately changes those callers.

On the same port, Anyone↔LAN/token changes reuse the accept sockets and reversibly update policy.
A wildcard↔loopback scope change overlaps the same OS bind: acquiring both simultaneously is not
possible. That path stops only accept tasks, binds the new address set, and restores the old
configuration on failure. This is PLAN's "wherever possible" exception to holding the old socket;
an unsuccessful restoration is reported as degraded, not success. No reuse-port load balancing or
silently broad localhost bind is used.

## Consequences and limits

Tests use real sockets for binding, token enforcement, dual-loopback access, rollback and delayed
retirement; channel failures use a fake implementing ChannelOps. Startup integration into the
engine, the actual channel manager and RossTalk adapter, events forwarding and Health presentation
remain the explicitly marked C0/D/E integration seams (STATUS.md). This package changes no renderer,
pacer, supervisor, host-bus or UI files and adds no dependencies. Windows has cross-clippy evidence,
not a claim of native socket/filesystem execution.

## Alternatives considered

Independent settings writes lose updates; validation-only saves cannot roll back runtime failures.
A single saved-document view cannot describe failed undos. Keeping legacy HTTP signatures avoids
forcing a cross-package startup edit before the channel package is integrated.

## Amendment (2026-12-06, M4 package E, R1-8 and R1-1 follow-up; ADR 0125 §7–§8)

- **The access token never reaches a LAN peer in clear.** `GET /api/v1/settings` from a
  non-loopback peer answers `document.server.accessToken` as `{"set": true|false}`; a `PUT`
  whose `server.accessToken` is `{"set": true}` keeps the stored token and `{"set": false}` clears
  it, so a remote client can round-trip the document it read. A loopback peer (the app, for its
  Copy button) reads the token as saved. One home: `settings::snapshot_for_peer` /
  `settings::keep_stored_token`, over `diagnostics::settings_for_export`, which the diagnostics
  bundle uses too (R1-11).
- **A public bind that fails at startup no longer fails `open`.** Before the router is published
  (right after settings startup, §"Rebinding and access control"), `RebindableServer::apply`
  tolerates a failed bind: it records `ListenerStatus::Failed {port, scope, reason,
  suggestedPort}` for Health, returns a lease with nothing to undo, and reports no listener in
  `running()`, so the next PUT or Reapply plans the listener step. The document stays the
  effective one (the resource failed, not the file). After publication the step fails and rolls
  back as written above. The engine then records the private loopback port for the app and the
  private origin serves the user routes behind the same gate (ADR 0125 §8).
