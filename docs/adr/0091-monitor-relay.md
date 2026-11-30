# 0091. Monitor relay: one socket per channel across respawns, a watch cell per source, a credit per stored frame

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 part B worker (t_2d28b380); Franky to confirm at integration
- **Related:** PLAN.md §4.1 (monitor-only socket, credits, one frame in flight per WS client),
  §2.4a; M2 design M2-D6; ADR 0013 (monitor frames), ADR 0040; D-031 (preview browser after
  first air); UI.md rev 4 §2.2

## Context

M2-D6 says what the engine must do (listen on the monitor socket per child, relay to
`/ws/monitor/<channel>/program`, one frame in flight per client, return a credit as soon as a
frame is taken, newest frame kept per channel+source, no-signal after 1 s) but not how the
socket relates to output respawns (K5/K6), how the monitor `Hello`'s token is checked when the
control token is generated inside `children::launch`, or how "newest wins" is stored.

## Decision

1. **One monitor listener per channel, opened once by the engine** (`monitor::Hub::listen`),
   not per output process. The socket name goes into the output's `Launch` as a `monitor::Tap`;
   `children::launch` puts it in `NOPLAYOUT_MONITOR_NAME` and records the launch token it just
   generated on the tap (`Tap::expect_token`). A respawned output (same `Launch`, new token)
   connects to the same socket; its `MonitorUp::Hello` must carry the current token and
   `PROTO_VERSION`, else the connection is dropped before any frame is stored.
2. **Newest wins by replacement:** each (channel, source) has a `tokio::sync::watch` cell
   holding `Option<Arc<Latest { frame, received, seq }>>`. A new frame replaces the cell's value;
   nothing is queued anywhere. WebSocket clients subscribe to the cell.
3. **One credit per frame, returned the moment the frame is stored** (`MonitorDown::Credit{n:1}`),
   before any client is considered. The child's credit budget therefore only depends on the
   engine reading its socket, never on a browser.
4. **WebSocket service per client:** send the newest frame if its `seq` differs from the last
   one sent, then wait for the client's text `next`; frames arriving meanwhile replace each
   other in the cell. When there is nothing new, send `{"state":"no_signal"}` once the newest
   frame (or, before any frame, the connection) is 1 s old, once per silence; a new frame ends
   the silence.
5. **Token on the route:** the UI token comes from the `x-noplayout-token` header or, for
   browser WebSockets, `?token=` (ADR 0093). Loopback only, like every internal route.
6. **Preview:** the cell and the route exist for `preview`; no process publishes to it until the
   preview browser exists (`TODO(M3)`, STATUS.md; the renderer `Launch` carries `monitor: None`).
   A preview client sees `no_signal` after 1 s.

## Consequences

- A slow or stalled browser never costs the output process a credit (test
  `a_slow_client_never_stalls_the_child_and_gets_the_newest_frame`: 20 frames, 20 credits, the
  client then receives frame 20).
- Memory per channel: at most one JPEG per source plus one `Arc` per client; no growth.
- The engine's monitor listener lives for the engine's lifetime; an output process that is
  killed and respawned reconnects without any supervisor involvement.
- Rejected: a listener per output process (would need the supervisor to re-plumb the hub on
  every respawn, and would race the respawn's `Hello`); queueing frames per client (PLAN §4.1
  forbids it: browser WebSockets have no receive backpressure).
