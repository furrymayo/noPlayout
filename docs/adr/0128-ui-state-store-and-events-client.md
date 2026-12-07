# 0128. UI state store and the `/ws/events` client: one store, frames in revision order, refetch only where a frame cannot carry the change

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 UI round, package U0-web; decision written in the UI plan §2 ADR-A)
- **Related:** PLAN §2.14 (the engine is the only authority), §2.9.2; ADR 0123 §13 (`rev`-ordered events, lagged → snapshot), ADR 0125 §5 (`/ws/events` frames, `?since`, health and settings frames), ADR 0004 (Svelte 5); plan §1.9 GAP-E3 (show event content, U0-engine); UI.md rev 4 §0.2 (top bar states)

## Context

Every M4 screen reads the same engine state: the playout snapshot (tally, cued and on-air
entries per channel, pending changes, the restore offer, autosave), the open show document,
health (1 Hz, on change) and the settings document with its recovery status. The engine already
publishes all of it on one socket, `/ws/events`, as `{rev, kind, payload}` frames with a
`snapshot` first unless the client's `?since` is current; a subscriber that lags is sent a
snapshot, never a gap (ADR 0125 §5). The question for the UI is where that state lives, how a
frame becomes screen state, and what happens when the socket goes quiet.

## Decision

1. **One store.** `web/ui/lib/store.svelte.ts` holds Svelte 5 `$state` slices: `playout`
   (the `PlayoutSnapshot` shape as the engine serialises it), `document` (the ADR 0117 `Show`),
   `health`, `settings {document, rev, status}`, `link` (`connecting | live | stale |
   stopped`), `engine` (what the app shell reports: mode, port, origin, launch token, data
   dir; state `starting | running | unreachable | stopped | attachedNoToken`), and `lastRev`.
   Screens read the store; nothing on screen is derived from the UI's own requests.
2. **Frames in revision order.** `applyFrame(frame, hooks)` is a pure function of the store:
   `snapshot` replaces the `playout` slice; `tally` sets `tally[]` and `selected`; `playout
   {op: pending | update | discardPending}` maintains `pending`; `restore` sets or clears
   `restoreOffer`; `autosave` sets `autosave`; `health` and `settings` replace their slices.
   A frame whose `rev` is below the last applied one is dropped (the events client drops it
   too). There is no gap detection beyond reconnecting with `?since=<lastRev>`: the server
   guarantees no gap.
3. **Refetch hooks, coalesced.** Three frames cannot carry their change today and ask the
   session for one coalesced GET: a `show` frame without GAP-E3 content (ids only) or another
   show opened → `GET /rundown`; a `playout` op that moved strip state the frame does not
   carry (cue, take, next step, out, clears, custom action: the on-air entries' step, phase,
   `atEnd` live only in the snapshot) → `GET /playout`, applied only if its `rev` is not below
   `lastRev`; a `settings` frame with a new `rev` → `GET /settings`. When U0-engine ships
   GAP-E3 (`items[]`, `order[]`, `groups[]`, `takeIdKeys[]`, `show` on the `show` payload) the
   delta is applied in place by `applyShowDelta` and the refetch stops; the field names are
   the contract in `types.ts`.
4. **The events client** (`web/ui/lib/events.ts`) reconnects on its own: a text ping every 5 s
   while open; no frame for 10 s → `link = stale` (the top bar's "● ! Playout engine not
   answering · retrying"), the socket is closed and reopened with `?since`; a connect that
   never opens is classified by one `GET /api/v1/health` (503 → "noPlayout is starting…",
   no answer → not answering) and retried after 1 s; a server close after open reconnects
   after 1 s. The socket factory, the probe and the timers are injectable, so the client is
   tested with a fake socket and fake timers.
5. **The session** (`web/ui/lib/session.svelte.ts`) is the only writer besides `applyFrame`:
   it polls the app's `engine_status` once a second into the `engine` slice, reconnects the
   socket when the origin or token changes, and owns the three coalesced refetches.
   Monitors stay separate binary sockets (ADR 0124 §3, ADR 0133).

## Consequences and verification

- Tally and strip changes reach the screen on the event, not on the request's answer
  (sub-100 ms on loopback); a refused op changes nothing on screen.
- Until GAP-E3 lands, a keystroke in the data panel costs one `GET /rundown` per committed
  edit (coalesced); at 300 items that is ≈ 600 KB per edit, which is why GAP-E3 is in the
  same round.
- `web/ui/lib/store.test.ts`: snapshot replaces, tally/playout/restore/autosave/settings
  deltas, old rev dropped, equal rev applied, show frame → refetch vs in-place delta,
  `applyShowDelta` rules, stale `GET /playout` never overwrites newer events.
- `web/ui/lib/events.test.ts` (fake socket, fake timers): order and drop, ping every 5 s,
  stale after 10 s with reconnect `?since=<lastRev>`, first connect without `since`, close
  after open → retry 1 s, 503 on connect → starting, no answer → unreachable, stop, no URL.

## Alternatives considered

- Polling `GET /playout` at 4 Hz: rejected (tally latency, two channels of JSON every 250 ms
  on the mini).
- Per-component fetches: rejected (no single truth; two screens could disagree about air).
- Client-side gap detection on `rev`: rejected (the server never sends a gap; a reconnect
  with `?since` is the whole recovery).
