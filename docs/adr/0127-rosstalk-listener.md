# 0127. RossTalk-compatible listener: framing, command map, GPI rule, deviations from XPression, UDP

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-06
- **Deciders:** franky (card t_d0d66944, M4 package R; decisions written in the package brief)
- **Related:** PLAN §2.9.3, §2.7, §2.11, §2.12, §7 M4 task 5; D-010, E-037; ADR 0108 (framebuffer n = channel n+1), 0115, 0121 §10 (the placeholder this replaces), 0122, 0123 (D1's `PlayoutHandle`); Robin's research report "noPlayout RossTalk listener: exact bytes from Companion's XPression module and a Carbonite XPression device" (2026-12-06) and its fixture file, copied to `crates/noplayout-core/tests/fixtures/rosstalk/`; UI.md rev 4 §4 (Remote control), §6 (Health)

## Context

Companion's `rossvideo-xpression` module and a Carbonite "XPression" RossTalk device send
uppercase `VERB arg:arg:arg` lines ending in CRLF on a persistent TCP connection (one or
more at once) and never read a reply. Robin's report fixes the bytes for Companion (read from
the module source at v2.1.0; v2.0.0 in Companion 3.0–3.3 sends `CRLA` for Clear All), the
XPression grammar (four Ross documents agree: CRLF, case-sensitive, zero-based framebuffers,
padded or unpadded numbers, negative layers), and leaves the Carbonite's exact formatting
and channel base unverified until a capture. noPlayout's items are addressed by Take ID (D-005)
and its channels by slot (ADR 0108), so the listener is a map from that grammar onto D1's
`PlayoutHandle` ops, inside the settings transaction (PLAN §2.11) and the access scope (§2.12).

## Decision

1. **Framing** (`rosstalk::parser::Framer`). One buffer per TCP connection (and per UDP
   datagram). CRLF, LF and CR each terminate a line; CRLF is one terminator even when the CR
   and LF arrive in different segments, so no empty command appears between them. Empty lines
   are no-ops. A line longer than 4 KiB is dropped, logged once per connection, and the buffer
   resyncs at the next terminator. Bytes without a terminator are never executed (a Carbonite
   "Custom Cmd" with no terminator, and a bare `"NEXT"` datagram, do nothing). ASCII only: a
   line with a non-ASCII byte (invalid UTF-8 included) is unknown.
2. **Verbs** are case-sensitive uppercase as XPression's: `cue …` is unknown. `NOOP` and
   `noop` (the Carbonite ping and XPression's own keepalive) are silent no-ops, never logged.
   `CRLA` is accepted as an alias of `CLRA` for the Companion 3.0–3.3 bundled module and
   logged once per connection as a deliberate divergence (a real XPression ignores it).
3. **Numbers** are base 10 always: `0005` = 5, `0010` = 10, never octal. Take IDs, framebuffers
   and GPI numbers are unsigned; layers may be negative; values saturate rather than wrap. A
   Take ID 1–9999 names a noPlayout item; any other value is answered "No item N in this
   show" exactly as an unknown Take ID is: values that fit `u16` go to D1 (which lists them in
   Health `playout.unknownTakeIds`), larger ones get the same words from the listener (no item
   can have them). A layer outside 1–998 for an item op is refused in the listener with "Layer
   L isn't between 1 and 998." (999 stays D1's reserved layer too), logged, nothing sent.
4. **Framebuffer → channel.** Wire framebuffer `b` addresses channel `b + 1` (ADR 0108), in
   one function (`exec::channel_of_framebuffer`). A framebuffer whose channel does not exist, is
   not running or is held is refused by D1 ("Channel N isn't running." / "Channel N is being
   changed…"), logged. The Carbonite's channel base is unverified (research §2): the mapping
   lives in that one function pending a capture (`nc -lk 7788 | xxd` against a Carbonite,
   ~5 minutes of Caleb's time).
5. **Command map** (`rosstalk::exec`, onto D1's ops; package R added the thin ops
   `cue_selected`, `select_adjacent`, `takeid_cue_at`, `takeid_take_at` and `out_layer` in
   `src/playout/`, each with a test):

   | Wire | noPlayout |
   |---|---|
   | `CUE` | cue (re-preload) the selected item |
   | `CUE id`, `CUE id:b`, `CUE id:b:l` | cue by Take ID with the channel/layer override; a missing half is the item's own; an override equal to the item's target is a plain cue |
   | `TAKE id[:b[:l]]` | cue with the override, then TAKE, in one actor step |
   | `SEQI id[:l]` | TAKE by Take ID on the item's own channel, layer override if given |
   | `SEQO id` | OUT that item |
   | `READ` | TAKE the selected item |
   | `NEXT` | TAKE & ADVANCE (at the last item the take happens; the advance refusal is a log note) |
   | `UP` / `DOWN` | select the previous / next rundown item: D1's select cues, so these cue; clamped at the ends; the first item when nothing is selected; "This show has no items." on an empty show |
   | `FOCUS id`, `UPNEXT id` | cue by Take ID (the selection and the preview) |
   | `CLFB b` | clear every layer of that channel except 999 |
   | `CLFB b:l` | OUT that layer |
   | `LAYEROFF b:l`, `LAYEROFF b:l1:l2` | OUT each layer in the range (empty layers counted, not refused; a reversed range refused) |
   | `CLRA`, `CRLA` | CLEAR ALL, 999 untouched |
   | `UNCUE id`, `UNCUEALL` | not supported (D1 exposes no uncue): logged, nothing happens |
   | `GPI n[:state]` | §6 |
   | `SWAP*`, `RESUME*`, `CHAN*`, `CC`, `DATALINQKEY`, `TEMPLATEDATA`, anything else | unknown |

   Unknown verbs and malformed arguments (`TAKE 1.5:0:1`, a trailing space, too many fields)
   are logged, rate-limited per connection (the first 5, then one summary line per minute),
   never fatal; the connection stays open; **nothing is ever sent back** on TCP or UDP.
   Refusals from D1 are logged at info with its UI.md words. A command that ran is logged at
   info with peer, transport and verb when the peer is not loopback (PLAN §2.12 rail 4), at
   debug otherwise; TCP and UDP share the one decision (`done_level`).
6. **GPI rule** (gap G3, Caleb's answer pending; franky's pick built): `GPI n` with any state
   but `:0` = TAKE Take ID `n` (cue-and-take, as `TAKE n`); `GPI n:0` is ignored. It lives in
   `exec::gpi_take_id` alone, so a configurable GPI table can replace it.
7. **Transport.** A TCP listener and a UDP socket on the same port (a Carbonite device can be
   set to UDP; a datagram carries one or more terminated commands, run in order). Both bind
   where the HTTP port's access scope binds (§2.12, `http/rebind.rs`): "This computer only" →
   `127.0.0.1` and `::1` (TCP and UDP each), so a controller whose `localhost` resolves to
   IPv6 first reaches it; a `::1` bind that fails because the host has no IPv6
   (`AddrNotAvailable`/`Unsupported`) is tolerated and logged once, any other `::1` failure
   fails the step like an IPv4 one. Anyone or LAN → all IPv4 interfaces (the IPv6 wildcard is
   not bound), with LAN peers checked
   per connection and per datagram through `Scope::allows` and refused connections closed at
   once. At most 16 concurrent TCP clients: the 17th is accepted and closed, logged like
   reconnect churn. No idle timeout. Reconnect churn (admitted connections, scope refusals and
   cap refusals) is logged at most once per minute per peer IP, with the count of connections
   not logged; the churn table remembers at most 1024 peer IPs, the oldest evicted first, so a
   spoofed-source UDP flood cannot grow it. Both sockets are
   acquired or neither (every address's pair, before any task starts): a UDP or `::1` bind
   failure leaves no TCP or IPv4 listener behind. The acceptor owns its
   connections (a `JoinSet`): stopping a listener closes every client it accepted and releases
   their slots, so "RossTalk off", a port change, a scope tightening and shutdown leave no
   connection in control.
8. **Settings integration.** `rosstalk::RossTalkListener` implements `RossTalkOps` and replaces
   ADR 0121 §10's disabled-only placeholder. `RossTalkOps::apply` now takes the HTTP port's
   `Scope` and `Step::RossTalk` carries it; `plan` emits the step when the block changes, and
   also when only the scope changes while the listener is enabled (a policy change on the
   running sockets when the bind family is the same; a rebind on the same port when it moves
   between loopback and wildcard, the old sockets stopped first and rebound if the new bind
   fails). A port change binds the new port before the old one is released; the old listener
   is held until commit (its clients stay connected and in control until then) and restored on
   undo; at commit it stops and closes its clients. A disable does the same at commit, and a
   same-port family switch closes the old sockets' clients before the new bind (§7). A port in
   use fails the apply with "Port N is in
   use by another program." (franky's text; UI.md §4 words the HTTP port's as "already used")
   and the old listener keeps running. If, on a same-port family switch, the new bind fails
   and the old sockets cannot be rebound either, nothing listens: Health says `failed` with
   the reason and the running configuration is reported as disabled, so the next apply of an
   enabled document plans the step again instead of seeing it as already running. Off by
   default (D-010). Harness mode keeps RossTalk
   steps as before (the harness filter excludes listener and channel steps only).
9. **Health** gains `rosstalk: {enabled, port, state: off|listening|failed, reason?, tcpClients,
   lastCommandAt?, unknownCount}` (additive, `health.rs`). `failed` with a reason means the
   last attempt to enable the listener failed and nothing listens. It is set by a failed
   enable at settings startup (before any configuration was applied) and kept across the
   startup fallback (the disabled apply that follows), and by the double failure of §8; it is
   cleared by a later successful apply or an operator's disable. A failed enable at runtime
   does not set it: the previously applied configuration is still running, so Health reports
   that one (`listening` on the old port, or `off`), and the settings store's "Nothing changed:
   your previous settings are still running" carries the reason. `unknownCount` counts
   commands not understood; unknown Take IDs are D1's
   (`playout.unknownTakeIds`, logged through the same op the API uses).
10. **Concurrency.** One task per TCP connection, commands awaited in arrival order per
    connection through `PlayoutHandle` (its 10 s timeout); a slow op never blocks reading
    other connections. The UDP socket is one such task. Commands that arrive before the
    playout actor exists (the settings startup apply may bind the port first) are dropped
    with one log line per connection. No lock is held across an await.

## Consequences and verification

- A Companion XPression connection or a Carbonite XPression preset drives noPlayout
  unchanged by Take ID; existing `CRLA` buttons from Companion 3.0–3.3 work.
- Tests (`rosstalk/tests`): the fixture table (every fixture line has an expectation and
  every expectation is a fixture line; sections A/B/D hard, C provisional, E behaviour),
  framing across segments and terminators, overlong lines, non-ASCII, case, padding,
  negative layers, values beyond `u32`, malformed arguments; the command map on D1's rig
  (real bus actors, fake page) for every verb, range and refusal; over real sockets a
  byte-exact Companion transcript (`CUE 12:0:1`, `TAKE 12:0:1`, `NEXT`, `READ`, `SEQO 12`,
  `CLFB 0`, `GPI 05`, `CRLA`, coalesced and split segments with an unknown verb between,
  `CLRA`) asserting playout state after each line and that nothing comes back; unknown Take
  IDs change nothing and are listed in Health; UDP datagrams (and no execution without a
  terminator); the 16-client cap; commands before the actor exists; the log limiters; and
  the settings transaction with the real listener over `FaultFs`: enable, port change, an
  unrelated edit leaving the sockets alone, disable, port in use (TCP and UDP halves), a
  startup with the port taken (last-good fallback, Health `failed`), a failed commit write
  undoing the new listener and a disable, and scope changes.
- Pending a Carbonite capture: the channel base and padding of section C.

## Alternatives considered

- Answering clients (an ack or error line): rejected; XPression documents none, Companion
  discards replies and a Carbonite's handling of unsolicited bytes is unknown.
- Case-insensitive verbs: rejected; XPression is case-sensitive and matching it keeps a
  misconfigured controller visible in the log rather than half-working.
- Executing a terminator-less tail at connection close or datagram end: rejected; it would
  execute partial lines under packet loss.
- Separate ports for TCP and UDP: rejected; a Carbonite's device entry has one port.
- Supporting `UNCUE` by disposing the cue slot from the listener: rejected; that is playout
  logic (D1 owns the cue slot and selection), left for a thin D1 op if wanted.
