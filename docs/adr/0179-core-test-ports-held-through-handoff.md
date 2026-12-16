# 0179. Core test ports are reserved and held through handoff

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-12-13
- **Deciders:** franky, card t_c6a3d84f (follow-up to M4-I5 review finding 4)
- **Related:** ADR 0139 (M4-I5 amendment: owned-socket test barriers), ADR 0115 (loopback
  scope binds `127.0.0.1` and `::1` as one set)

## Context

Many `noplayout-core` lib tests chose a "free" port by binding port 0, reading the number and
dropping the socket; the code under test bound that port later. Anything else on the host could
take the port in that gap: a sibling test's port-0 bind, or the ephemeral source port of an
outgoing connect. Under load (full core suite with parallel cargo lanes) the tests failed
intermittently. M4-I5 closed the gap for one RossTalk rig with a single-shot per-listener seam
(`use_prebound`); the other RossTalk tests, the settings listener tests, the channel settings and
launch tests, the API gate/rotation/monitor tests and the settings engine fixture still had it.

## Options considered

1. **Retry or serialize the affected tests.** Hides the race and slows the suite; ADR 0139 rules
   out a retried assertion or a serialized suite.
2. **Change the product API to accept pre-bound sockets** (the settings document carries a port
   number, the listeners bind it). A product change for a test problem; the card forbids it.
3. **A test-only reservation registry that the real binds consult under `cfg(test)`.** Tests
   reserve the complete socket set from port 0 and hold it; the production bind functions take
   the held socket for the exact address instead of binding.

## Decision

Option 3: `crates/noplayout-core/src/test_ports.rs`, compiled only for `cfg(test)`.

- `reserve_http(scope)` / `reserve_rosstalk(scope)` pick a port with a port-0 bind and, holding
  it, bind every other socket the real bind will open for that scope: loopback IPv4 and IPv6
  for "this computer only" (IPv6 skipped when the host has none, as the real bind does), the
  IPv4 wildcard otherwise; TCP for the public server, TCP and UDP for RossTalk. A collision on
  a second socket drops the attempt and picks another port; nothing is released in between.
- Held TCP sockets are bound but not listening: a connect is refused (so "nothing listens"
  assertions hold) and a competing bind of the same address and port fails while the socket is
  held (no `SO_REUSEADDR` until `listen`). The guarantee is exact-address ownership plus the
  in-place handoff below, not exclusion of every other bind of that port number: whether a bind
  to a different address of the same port is refused is OS-dependent. On Darwin a bind with
  `SO_REUSEADDR` to a specific address (e.g. `127.0.0.1`) succeeds while the IPv4 wildcard
  socket is held bound and not listening (reproduced in review t_ab8601ad). Nothing here relies
  on cross-address exclusion.
- `http::rebind` and `rosstalk::listener` bind through small `bind_tcp`/`bind_udp` helpers. Under
  `cfg(test)` they first take a reserved socket for the exact address and listen on it; outside
  tests they are the same tokio binds as before. A reserved port requested at an address it was
  not reserved for panics (a test bug), instead of falling through to a racy bind.
- Tests that play "another program holds the port" lend one socket out of the reservation and
  may hand it back (`lend_tcp`/`lend_udp`/`restore_tcp`), still without a gap.
- The registry replaces RossTalk's `use_prebound` seam. ADR 0139's suggestion-probe seam in
  `rebind.rs` (owned advisory sockets until repair) is a different case and stays.

## Consequences

- No core lib test reacquires a released free port; the remaining port-0 binds in lib tests keep
  their socket (or the registry does) until the code under test owns it. A test that needs a
  second port after a scope change reserves a fresh set rather than reusing a released one.
  Assertions that an address is free (e.g. `::1` after an "Anyone" apply) bind it only to prove
  nothing holds it; they never hand that port to the code under test.
- Cross-process integration tests cannot hand a socket to a separately started engine without a
  product change: `tests/token_persistence.rs` still writes a free port into `settings.json`,
  and the ignored real-CEF `tests/settings_startup.rs` does the same. STATUS records both.
- New tests that need a listener port use `crate::test_ports`, not a local `free_port()`.
- Rollback: revert the PR; production binds are unchanged outside `cfg(test)`.

## Amendment (2026-12-15, card t_9fb92c80): Windows excluded port ranges

Windows reserves excluded port ranges for system networking (for example, Hyper-V/WinNAT).
TCP and UDP have separate exclusion lists, so the UDP companion of a TCP port-0 pick can
land in a UDP-excluded range even though the TCP bind succeeded.

On Windows, WSAEACCES (10013) on a second socket is treated like `AddrInUse`: discard the
incomplete attempt and pick a new port from port 0. Rejected attempts' sockets stay bound
until the reservation returns or unwinds, so every attempt gets a new port.

Two bounds end the retries, each with its own diagnostic that names the last retried error
(review t_ebbeb907: unbounded retention hit `EMFILE` after 340 rejections at a 1024-descriptor
limit):

- **Attempts per reservation:** 1000 on Windows, where port-0 numbers come roughly in sequence
  and an excluded range (typically 100-port blocks, several of them) is walked one number per
  attempt; 100 elsewhere, the bound before this amendment, since only `AddrInUse` retries there.
- **Retained sockets, process-wide:** one count shared by every reservation in flight, so a
  parallel test run is covered, not just one call. Unix: one sixteenth of the soft
  `RLIMIT_NOFILE`, clamped to 4..64 (16 at macOS's launchd default of 256, 64 at 1024). Windows
  has no per-process descriptor ceiling for sockets; retained sockets pin port numbers there, at
  most one per rejected attempt, so 1024 sockets pin at most about 6% of the default 16,384
  dynamic ports and cover 1000 single-socket attempts. Every socket of a rejected set counts
  (a localhost RossTalk attempt can keep three).

Reaching the budget fails the reservation loudly. It never releases a rejected socket to keep
going, because the next port-0 pick could then return that port.

This is not release-and-reacquire: no socket of a rejected attempt was ever registered or
handed to a test, and nothing reserved is released. Linux/macOS still panic on any error
other than `AddrInUse`, apart from the existing unavailable-IPv6 skip.
