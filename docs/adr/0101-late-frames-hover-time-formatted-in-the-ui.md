# 0101. "Sending · late frames" hover: the output process reports the slow send's duration and UTC start, the UI formats the local time

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 polish worker (Claude Fable 5.1) on the brief E (t_2d28b380)
- **Related:** UI.md rev 4.1 §6 (per-output status cell); M2-D5 (`m2-design.md`); ADR 0090
  (health mapping); ADR 0047 (server timestamps); `crates/noplayout-output/src/ndi_sink.rs`
  (`NdiReport::snapshot`), `web/ui/health.ts` (`senderHover`, `clockTime`)

## Context

UI.md rev 4.1 §6 gives the hover on "Sending · late frames" as "A frame took ⟨n⟩ ms to send at
⟨time⟩ (limit 250 ms). Usually the network or a receiver can't keep up; check the receiver's
link.", ⟨time⟩ a local 24 h clock with seconds (§0.2). `health.ts` already appends the fixed
tail and expects the output process to put the first sentence in `NdiSenderStats::detail`,
which `NdiReport::snapshot` left `None` for `Slow`. The proto is frozen: `detail` is a
`String`. Nothing in the workspace formats local time: the engine's timestamps are UTC
(ADR 0047), `last_drop_utc_ms` is UTC milliseconds that the UI turns into a local clock with
`clockTime`, and the Rust standard library has no time zone. Formatting local time in the
output process or the engine would mean `localtime_r` on Unix plus a `windows-sys` path on
Windows, or a time-zone crate.

## Decision

1. The output process fills `detail` for `Slow` from what it has: the in-flight duration and
   the wall clock, as `A frame took ⟨n⟩ ms to send at @⟨utc_ms⟩`, where ⟨n⟩ is the whole
   milliseconds the current `submit` has been in flight and ⟨utc_ms⟩ is Unix time in
   milliseconds when that `submit` started (`SystemTime::now()` minus the in-flight time, so
   the monotonic `in_flight_since` and the wall clock stay in their own domains).
2. The UI formats the time: `senderHover` replaces a trailing `@⟨utc_ms⟩` with
   `clockTime(utc_ms)`, the same local 24 h clock the Dropped segment uses, then appends the
   tail. A `detail` without the marker is shown as it is (the hover still reads).
3. The engine passes `detail` through unchanged (ADR 0090), so the health JSON carries the UTC
   form like `last_drop_utc_ms`; any other consumer can format it for its own zone.

## Consequences

- No new dependency and no platform code: about ten lines in the output process and five in
  the UI, both unit-tested with fixed inputs.
- The hover text is exactly rev 4.1's once the UI has formatted it; the raw health JSON shows
  `@1764512345678` where a reader of the API would see a clock. That is the same trade
  `last_drop_utc_ms` makes.
- `Slow` is still reported only while a submit is in flight (the 60 s hold of rev 4.1 is a
  deliberate limit, STATUS.md), so the hover shows the send in progress; a finished slow send
  reaches the engine as `SenderStall` with its final duration.
