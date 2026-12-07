# 0129. Server-confirmed edits and the HTTP client: one routes table, one `call()`, problems by `kind`, loopback origin with the launch token

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U0-web; decisions written in the UI plan §2 ADR-B and ADR-C)
- **Related:** ADR 0125 §1 (RFC 7807 problems, the `kind` → status table, `Retry-After`, 202 while a renderer restarts), §6 (OpenAPI by construction), §8 (origin gate); ADR 0115 (settings problems, `If-Match`); ADR 0117 §9 (clients never compose remap text); ADR 0093 §2 (superseded for HTTP; its link and query-token rules stand); plan §1.9 GAP-E10 (CORS, U0-engine, ADR 0136), GAP-E11 (token file); UI.md §0.4

## Context

The M4 UI calls ≈ 45 routes, uploads multipart packages and must be driven from a plain
browser in the vite dev loop. ADR 0093 relayed the one M2 call through a Tauri command because
the webview could not post cross-origin; that does not scale to the control surface. The
engine's problems carry the plain message as `title` and the `PlayoutError.kind` as a field, so
the UI never has to match message text. Structural edits of the rundown must show the engine's
truth: a Take ID on screen is always the engine's.

## Decision

1. **Server-confirmed edits (ADR-B).** Structural edits (move, delete, Take ID, groups, pins,
   add) are sent and applied only from the response `Change` and the `show` event; a drag
   shows a drop indicator, never a reordered list, until the 200. Transport and cue requests
   change nothing locally; tally and the strip move on the event. Data typing is the one local
   echo: the field updates at once, `PATCH …/data` is sent 100 ms after the last keystroke per
   field, and a remote change to a *focused* field is held until blur. Settings forms are a
   local draft with a dirty diff against `settings.document@rev`, applied as one PUT with
   `If-Match`. (U1–U3 build the screens; the store's `applyChange` is the shared entry.)
2. **One routes table.** `web/ui/lib/routes.ts` is the only place the engine's paths are
   spelled, as OpenAPI templates (`/api/v1/rundown/items/{itemId}/cue`). A Rust test
   (`openapi_snapshot_matches_the_committed_fixture`) writes `/api/openapi.json` to
   `web/ui/lib/__fixtures__/openapi.json` and fails when the copy is stale; the vitest guard
   `routes.test.ts` asserts every template and method exists in that copy. Routes U0-engine is
   adding sit in `PENDING_ROUTES`; the guard asserts they are *not* yet served, so their
   arrival is a failing test that says "move it into `ROUTES`".
3. **One `call()`** (`web/ui/lib/api.ts`): adds `x-noplayout-token` (the launch token from
   `engine_status`; the app reads the persistent `<data>/engine.token` when it attaches,
   D-054 (a) / ADR 0136, so attached mode has the full UI; in browser dev a pasted token.
   `POST /api/v1/token/rotate` waits in `PENDING_ROUTES` for U3's "Change access key…"; after
   a rotation the session's next `engine_status` poll carries the new token)
   or `Authorization: Bearer <access token>` when there is no launch token; sends JSON unless
   the body is a `FormData`; sets `If-Match: "<rev>"` on request; parses
   `application/problem+json` into `ApiError {status, title, kind, detail, errors[], problem,
   retryAfter}`; returns `{status, body, accepted, etag}` with `accepted = (status === 202)`
   (the strip's "⟳ Renderer restarting · command accepted" badge, U2). A fetch that never
   answers is `kind: unreachable` with "noPlayout didn't answer in time. Try again."; no
   origin yet is `stopped`; 503 with the starting title is `starting`.
4. **Behaviour by `kind`, never by text.** `title` is shown verbatim (UI.md words by ADR 0125
   §1). `held` → one retry after `Retry-After` (1 s default), then the problem; `busy` → the
   restore-prompt hook (`registerRestoreHook`, U1 registers the prompt) and the problem;
   `notFound` on a Take ID route → the Take ID zone's red state; `invalid` with `errors[]` →
   inline by JSON pointer (`ApiError.fieldError('/channels/1/name')`); `unreachable |
   stopped | starting` → the top bar; anything else → an inline line or toast with the title.
   Settings problems keep ADR 0115's shape (`detail` is the message); answers without a
   problem body map by status through one table and never show the status code.
5. **Origin.** The UI stays at `tauri://localhost` (vite dev: `http://localhost:5173`) and
   fetches `http://127.0.0.1:<port>` directly; the engine answers CORS for exactly the app
   origins and `NOPLAYOUT_DEV_ORIGIN` (GAP-E10, one allow-list with the origin gate, ADR 0136).
   WebSockets carry `?token=`. A LAN browser is not an M4 surface. `tauri.conf.json`'s CSP
   `connect-src`/`img-src` gain `http://127.0.0.1:*` (U0-engine).

## Consequences and verification

- A route the engine drops or renames fails `npm test` before any screen breaks; a route the
  engine adds for the UI fails `npm test` until the client claims it.
- The dev loop is a plain browser against a harness engine with `NOPLAYOUT_DEV_ORIGIN` set;
  the same client code runs in both.
- `web/ui/lib/api.test.ts`: problem parsing (kind, errors, extras, Retry-After, settings
  shape, starting title, non-problem bodies), the status table, the behaviour table, token and
  bearer headers, path/query filling, `If-Match`, held retry once, busy hook, Take ID 404,
  invalid field paths, stopped/unreachable, FormData bodies.
- `web/ui/lib/routes.test.ts`: every template against the OpenAPI copy, pending routes absent,
  URL builders.

## UI-fix amendment (2026-12-07, D4)

Transport/cue operations (TAKE, TAKE & ADVANCE, NEXT STEP, OUT, CLEAR*, item cue and
Take-ID cue/take/next/out), custom actions (item and Take ID), undo and redo never
automatically retry a `held` refusal, including when a caller requests retry. The engine
title appears once in transport status, not in an additional toast; no delayed operation
remains. The retry allow-list is GET routes plus `itemPatchData` (field assignments);
every other route is denied retries by default and keeps its normal refusal display.
An `itemPatchData` held retry is skipped, returning the held problem, if a newer patch
for any of the same item's fields has been sent since, even if the newer patch has
already completed. Unrelated items/fields retain their one retry. Assignment alone
is not idempotent with respect to intervening edits. This supersedes the unconditional
retry in Decision 4 above.
The held transport title clears on the next accepted settings-commit frame or after
five seconds, whichever is first. Channels frames always carry the full map and may
arrive during an apply (including a renderer restart), so they never end a hold.
A new refusal restarts that timeout; no command is retained.
Regression tests: `lib/ui-fix-held.test.ts`, `lib/ui-fix-rereview.test.ts`, the mounted
custom-action tests and `lib/ui-fix-keys.mount.test.ts`.

## Access-key amendment (2026-12-07, D14/D15)

Every HTTP 401 becomes `tokenRequired` independent of the problem's kind, but the session
enters that state only if the failed request actually sent a current credential.
`attachedNoToken` wins when neither launch nor access credential is configured. Opaque
socket failures never trigger a probe without a credential in that upgrade. The top bar
uses the marked access-key wording. After three failed event upgrades, one bounded
authenticated settings GET distinguishes a 401 from an unavailable engine; while
`tokenRequired` or unreachable diagnosed by a probe/current HTTP failure, it repeats
every third failure. An unreachable probe or current HTTP failure clears the
credential-only diagnosis and reports unreachable through IPC polls.
Only running/tokenRequired are demoted by socket failures: starting, stopped and
attached-without-a-token remain authoritative shell states.
Rundown refetch invalidations survive an outage with retry delays of 250 ms, doubling
to a 5 s cap while the event link is down. Recovery wakes pending work immediately and
resets the delay to 250 ms; successful GETs alone do not establish link readiness.
A GET never establishes readiness; authenticated event state restores it. Credentials
changing explicitly reconnect the socket and re-arm classification.
A token-only change reconnects events and both monitor sockets without clearing
playout, document, health, settings, revision floors or generation; only a changed
engine epoch clears those slices. Socket credentials are tracked separately from the
mutable store, since Settings updates the store before the next IPC poll. `starting`
is an explicit shell mode; `paths: null` hides storage rows. Regressions exercise the
real session, top bar and monitor components in `lib/ui-fix-session.mount.test.ts`.

## Alternatives considered

- Relaying every call through Tauri commands: rejected (≈ 45 routes, multipart import, no
  browser dev loop).
- Serving the UI from the engine's private origin into a Tauri window with remote IPC:
  rejected (window URL known only after start, remote-domain IPC capability, a bigger shell
  change).
- CORS via tower-http's `cors` feature: rejected (a pin/feature change for ≈ 40 lines).
- Optimistic reorder with rollback: rejected (a refused move or a remote edit mid-drag shows a
  rundown the engine does not have).
