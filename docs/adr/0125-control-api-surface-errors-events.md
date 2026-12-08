# 0125. Control API surface: `/api/v1` routes, one error model, status mapping, the Take-ID action route, events and revisions

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 package E; decisions written in the package brief)
- **Related:** PLAN §2.9.1, §2.9.2, §2.11, §2.12, §2.13.2, §7 M4 task 4; ADR 0021, 0026, 0027, 0034, 0108, 0115 (and its amendment below), 0117, 0121, 0122, 0123, 0126; UI.md rev 4 §2.7, §2.10 (b), §4, §6; D-005, D-009, D-010, D-032; round-1 review R1-1, R1-8, R1-11, R3-7

## Context

D1 built the playout service behind one `PlayoutHandle` whose every method answers
`PlayoutError {kind, message, fields}` in UI.md words (ADR 0122/0123). The settings store serves
`/api/v1/settings` with RFC 7807 problems (ADR 0115). Companion and Stream Deck buttons need the
Take ID routes (D-005) and the D-032 (b) action route; the app needs the rest of PLAN §2.9.2 for
M4; everything must share one access gate, one error shape and one documented surface. Round 1
left three API-shape follow-ups to this package: the engine must survive a public port held by
another program (R1-1), a LAN peer must not read the access token (R1-8), and diagnostics must
redact (R1-11).

## Decision

1. **One error model.** `/api/v1` and `/ograf/v1` answer RFC 7807 `application/problem+json`
   `{type: "about:blank", title, status, detail?, errors?, kind?}` (`http::ApiProblem`). `title`
   is the plain UI.md message from `PlayoutError`/`ShowError` (never paths, JSON, serde text or
   stack traces; refused bodies are logged and answered with plain words). `errors[]` carries
   the per-field errors of a 422. One mapping function, `ApiProblem::status_for`: `NotFound`
   404, `Invalid` 422, `Conflict` 409, `NotOnAir` 409, `Held` 409 + `Retry-After: 1`, `Busy` 409,
   `Failed` 500; a table test covers every kind. An op accepted while the channel's renderer is
   restarting answers **202** with `renderer: "restarting"` (the state and journal changed; the
   page catches up). The settings routes keep ADR 0115's problem shape (generic title, message
   in `detail`); the gate's 401/403 are theirs.
2. **`/api/v1` routes** (PLAN §2.9.2 for M4): `GET /rundown` (the show document), `GET /playout`
   (D1's snapshot), `POST /rundown/take|take-and-advance|next-step|out` (optional
   `{selector}` body, default the selected item), `/rundown/clear-layer` (`{channel, layer}` or
   nothing), `/rundown/clear-all` (every running channel is attempted; 200 `{actions, failed:
   [{channel, note}]}`, an error only when nothing could be cleared), `POST
   /rundown/items/{itemId}/cue|update-now|discard-pending` (discard on an off-air item is 409),
   `PATCH /rundown/items/{itemId}/data` (merge patch, `null` removes), `POST
   /rundown/items/{itemId}/action/{actionId}` (pinned actions, D-032 a), **`POST /rundown/edits`**
   with ADR 0117's `Edit` tagged by `op` (add, insert, delete, move, duplicate, paste, import,
   renumber, Take ID set/swap, data, pin, groups, keys: one route, the model's wire shape),
   `POST /rundown/undo|redo`; Take ID: `GET /takeid/{n}`, `POST /takeid/{n}/cue|take|next-step|out`
   and the D-032 (b) route, final name **`POST /api/v1/takeid/{n}/action/{actionId}`**, payload =
   the JSON body, UI.md §2.10 (b) texts (404 "No item 47 in this show", 409 "10 Scorebug isn't on
   air", 422 with the field errors). `{n}` that is no number answers the same 404 text; a number
   no show can have (0, 10000) still goes to the engine so Health lists it. Library: `GET
   /library`, `GET|DELETE /library/{graphicId}`, `POST /library/import` (multipart `file`, 512 MiB,
   streamed to a temp file into the library's import). Shows: `GET|POST /shows`, `POST
   /shows/{showId}/open`, `/shows/save` (202; a new thin `PlayoutHandle::save_now`),
   `/shows/save-as`, `/shows/rename`. Restore: `GET /restore`, `POST /restore {accept}` (answers
   `{accepted, restored, skipped, failed: [{channel, note}]}`, the same `failed` shape as CLEAR
   ALL). Health:
   `GET /health` (plus `settings` status and `listener`), `GET /diagnostics`. Settings and the M2
   output routes are unchanged. Data-source routes are M4.5: absent (plain 404), not stubs. Every
   body is capped at 1 MiB (413) except the import.
3. **Channel layer bound.** The channel's configured layer count bounds every item target and
   `/ograf/v1` load at the API edge (`api_v1::check_target`, 422 "Channel N has layers 1 to L.")
   when the channel manager is present; the engine keeps the reserved-999 rule (ADR 0123 §2).
4. **`/ws/events`.** JSON frames `{rev, kind, payload}`: D1's `tally`, `playout`, `show`,
   `restore`, `autosave`, plus `health` (sampled at 1 Hz, sent only when it changed, uptime
   ignored) and `settings` (the store's committed revisions, forwarded; closes the store's
   `TODO(M4-D)`). On connect: unless `?since=<rev>` is the current revision, one `snapshot` frame
   (D1's snapshot) first; then always one `health` and one `settings` frame; then live events. A
   lagged subscriber gets a snapshot through D1's `EventStream`, never a gap; events at or below
   a sent snapshot's revision are not repeated. Health/settings frames carry the latest playout
   revision. Tally payload per item: `{itemId, takeId, name, onAir: [{channel, layer}], cued:
   [channel]}` so a Companion button lights by Take ID. Same gate as HTTP (`?token=` for browser
   sockets; the launch token from loopback, ADR 0115).
5. **OpenAPI** (ADR 0027): every `/api/v1` handler is registered through `utoipa_axum::routes!`,
   so registration and documentation are one act; the settings and legacy M2 handlers are
   annotated and merged; `/api/openapi.json` and the Scalar page at `/api/docs` (rendered from
   `utoipa_scalar::Scalar::to_html`, no extra feature). A test asserts every expected route is
   documented and every documented `/api/v1` route is served (never a bare 404/405).
6. **Library graphic ids.** The library keeps `index.json` (`Library::graphics/graphic/
   graphic_id_of/delete_graphic`): each manifest `id` gets one stable UUIDv7 at its first
   import, with its versions (content hashes) newest last; a missing index is rebuilt from the
   version directories, each of which carries its graphic id in `.graphic-id` so the rebuild
   keeps the ids (review R-E finding 10). The index is held in memory: loaded and reconciled at
   `open`, rewritten by imports and deletes (and `rescan`); every read, including the playout
   actor's `graphicId` resolution and `/ograf/v1`'s instance listing, comes from memory and
   scans no directory (review R-E finding 5). That id is the `/ograf/v1` `graphicId`, the `GET /api/v1/library` id and
   the show model's `graphic.id` (ADR 0117); `LibraryGraphics::resolve_url` accepts it and loads
   the current version (closes D1's `TODO(M4-E)`). Delete removes every version's directory;
   it is refused 409 while any instance or rundown item uses the graphic (any version).
7. **Diagnostics and redaction.** `GET /api/v1/diagnostics` is the "Copy diagnostics" bundle:
   versions (engine, OS, CEF, Chromium, NDI runtime), the settings document with token fields as
   `{set}`, the settings status, the health snapshot, the last 500 log lines. One redaction
   function (`diagnostics::redact_text/redact_value`) removes the access and launch tokens,
   `token=` query values, `Bearer`/`Basic` credentials, `x-noplayout-token` headers, values under
   secret-looking JSON keys (NDI/source credentials) and reduces home paths to `~`; the same
   function redacts the settings status Health and `GET /settings` show (R1-11). R1-8: a LAN peer's
   `GET /settings` reads `accessToken: {set: true|false}`; a PUT that sends that shape keeps the
   stored value (`{set: false}` clears it); loopback (the app's Copy button) reads it as saved.
8. **Public port failure at startup** (R1-1 follow-up). Before the router is published (which
   ADR 0121 §7 does right after settings startup) a failed public bind is tolerated:
   `RebindableServer::apply` records `ListenerStatus::Failed {port, scope, reason, suggestedPort}`
   (the next free port above the configured one, probed and released, not bound) and the
   settings startup proceeds with the document as effective; `running().listener` is `None`, so
   the next PUT or Reapply plans the listener step. Health reports it under `listener`; the engine
   records the private loopback port in the instance lock so the app reaches it, and the private
   origin serves the user routes behind the document's access token (`http::private_router`,
   gated with the same rule; every peer there is loopback, so the launch token admits the app and
   renderer assets stay ungated). The operator fixes the port in Settings → Remote control
   (UI.md §4 "Port 8686 is already used by another program. [ Use 8687 ]"). After publication the
   same failure is a refused step with a rollback, as before.

   **Browser rules** (review R-E findings 1 and 6; `http::rebind::refuse_origin`, ahead of the
   scope/token rule on both the public listener and the private origin). Every request's `Host`
   must be an IP literal, `localhost`, the OS host name or `<hostname>.local` (any port); anything
   else is a DNS-rebinding read and answers 403. For every method other than GET/HEAD/OPTIONS:
   a request without `Origin` is unchanged (curl, Companion, RossTalk bridges); an `Origin` that is
   exactly the packaged app's own webview origin (`PACKAGED_APP_ORIGIN`: `tauri://localhost` on
   macOS and Linux, `http://tauri.localhost` on Windows; the whole origin, ASCII
   case-insensitive, no other port, scheme alias or the other platform's form) is admitted
   first, whatever its `Sec-Fetch-Site` (amended 2026-12-07: WKWebView marks every request from
   `tauri://localhost` to the engine `cross-site`, so the old order refused the app's own TAKE on
   the mini; narrowed the same day after review t_5862947a R2: the first version admitted any
   `tauri://localhost:<port>` and `http(s)://tauri.localhost:<port>`, and a real page served by
   a local server at `tauri.localhost` sends such an origin itself); otherwise `Sec-Fetch-Site:
   cross-site` is 403, including the development origin (ADR 0136 §5) and the engine's own
   origins; the development origin, when set, is admitted only when the request is not
   cross-site; one of the engine's own public origins (scheme `http`, host
   `127.0.0.1` / `localhost` / `[::1]` / the address the request reached, port = the public port)
   is admitted; the private renderer origin (`http://127.0.0.1:<private port>`) is admitted only
   with the launch token from loopback, which the app relay (ADR 0093) carries and an OGraf
   graphic running in CEF does not; anything else is 403, logged once per origin per minute
   (the origin only, never the URI or a token). A browser page on another site can therefore not
   fire a take, a clear or a settings change with a "simple" cross-site POST, and a third-party
   graphic cannot reach the user routes from inside the renderer.

## Consequences and verification

- Nothing above `PlayoutHandle` matches strings; adding a `PlayoutError` kind fails the table test.
- Tests (real engine router over the playout rig with a fake page, real sockets): every Take ID
  route and text, rundown ops, edits, the undo guard, held/stopped/restarting statuses, shows and
  restore, health and diagnostics, body refusals, the starting 503; `/ws/events` snapshot/since,
  tally, settings and health frames; the gate on every documented route for LAN and loopback
  peers and the real gated listener; OpenAPI completeness; the held port at startup; the
  redaction table; R1-8 pure functions and the PUT round trip.
- The model's Take ID conflict options ("Use 16 (next free)", "Swap with Scorebug") do not cross
  `PlayoutError` (kind and message only); the UI round needs them (reported).
- Not verified here: a real app session against the private origin, the Scalar page in a browser
  (its script loads from a CDN), anything on the mini.

## Alternatives considered

- Awaiting the page result on `/api/v1` ops: rejected for buttons (latency); `/ograf/v1` must
  (its responses carry the graphic's `statusCode`) and does, with a 14 s bound (ADR 0126).
- One route per edit kind: rejected; the model already defines one tagged wire shape.
- Rejecting a startup bind failure (exit, as before R1-1): rejected; it locks the operator out of
  the one place that can fix it.
