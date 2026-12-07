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
2. **Events v2 (common-ui item 14, 2026-12-07).** Frames carry `{rev, epoch, kind, payload}`.
   `epoch` is the engine process identity, independent of its persistent credential. A new
   epoch resets every slice and revision floor before accepting the new process's state.
   Generation-scoped HTTP requests (including edit responses and held retries) cannot cross
   that boundary. Old socket callbacks are detached and generation-checked.
3. **Separate revisions.** `lastRev` is only the consumed-event cursor used by `?since`.
   Snapshot, channels, tally, pending, restore and autosave have separate response floors;
   show document revision and settings revision are independent of the event revision.
   Equal-rev health/settings frames still deliver. A GET never advances the event cursor;
   a response older than a relevant slice cannot overwrite it. Edit responses older than
   the known show revision are ignored. A same-show recovery snapshot invalidates a document
   whose fetched revision differs. An incomplete ids-only Change (including metadata-only
   transactions) refetches; complete contiguous GAP-E3 deltas apply in place. Fetched
   documents synchronize the show name displayed by the shell.
4. **Channels and refetch.** `channels` frames replace the slot-keyed `channels` object from
   the snapshot only at a newer channel revision, including delayed renderer commits and
   direct OGraf operations. Show replacement invalidates rundown and playout. Transport-time
   GETs are interim reads, never proof of the eventual result. Refetches coalesce to one in
   flight plus one follow-up; failed or too-old reads stay pending and retry after 250 ms.
   Requests time out after 5 s and are cancelled on stop/epoch change. Rundown GET has no
   revision on the wire here: the session captures show id/revision at request start and
   rejects/retries a read if that target changed while it was in flight.
5. **Liveness/readiness.** The server sends a `heartbeat` after 5 s without another frame.
   15 s without a valid frame closes and reconnects with `?since`; no unanswered text ping.
   A successful `/ws/events` upgrade is the readiness gate, not GET health (which may return
   200 while events refuses with 503). Browser WebSocket APIs hide upgrade error status:
   an unopened initial socket is shown as starting and retried at 1 s; after prior contact
   an upgrade failure is unreachable. No claim to distinguish 503 from 401/network failure
   is made in the browser. Only delivered state marks the session running, so a nullable
   browser/IPC health sample cannot put a live session permanently back into starting.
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
- `web/ui/lib/events.test.ts` (fake socket, fake timers): order/drop, idle server
  heartbeats without text pings, 15 s silence and `?since`, upgrade failure/retry and stop.
- `recovery.test.ts` and `session.test.ts`: same-show recovery, metadata-only Changes,
  HTTP/event interleavings, old edit response rejection, low-rev new epoch with old HTTP/socket
  callbacks, delayed channel commits, coalescing and persistent retries, settings catch-up,
  document read crossing a remote edit, and readiness surviving null IPC health samples.
- Events-v2 transport shapes are faked until U0-engine integrates; these tests are not native
  restart, renderer or browser WebSocket-503 integration evidence.

## Alternatives considered

- Polling `GET /playout` at 4 Hz: rejected (tally latency, two channels of JSON every 250 ms
  on the mini).
- Per-component fetches: rejected (no single truth; two screens could disagree about air).
- Client-side gap detection on `rev`: rejected (the server never sends a gap; a reconnect
  with `?since` is the whole recovery).
