# 0082. NDI trait shape (`NdiApi` / `Runtime` / `Sender`, owned `Frame`) and how NDI lanes join M1's lane set

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker A (t_2d28b380), under Franky's M2-D2, M2-D3, M2-D4
- **Related:** PLAN.md §2.4a, §2.10.1, §4.2 (`SenderStall{name, …}`), §5.4; ADR 0007, ADR
  0049, ADR 0055; E-040

## Context

ADR 0007 puts grafton-ndi behind "our own trait" without saying what the trait looks like.
M2-D3 fixes the runtime behaviour (one sender thread per plane, three owned frames, async
submit, `connection_count` once a second on the sender's thread) and requires the output
process to be testable with a fake. M1's lane set was fixed at start; M2-D2 replaces senders at
run time while dump lanes keep running.

## Decision

**Traits (`noplayout-ndi`).**

- `NdiApi::detect() -> Result<Box<dyn Runtime>, RuntimeMissing>`: detection is a method so
  "Check again" is the same call again; nothing caches a failure.
- `Runtime::{version(), create_sender(&SenderConfig) -> Box<dyn Sender>}`: the rate is checked
  at creation (`FrameRate::new`), `clock_video(false)` always.
- `Sender::{submit(Frame) -> Option<Frame>, reclaim(), connection_count()}`: an owned
  `noplayout_ndi::Frame { width, height, format, rate, timecode_100ns, metadata, data: Vec<u8> }`
  goes in and the displaced one comes back, which is grafton's `submit_video` contract made
  SDK-free. The grafton implementation adopts the `Vec` into a `VideoFrame` and gets it back
  with `into_data`, so no pixel copy happens at the boundary (a test checks the pointer).
- The receiver API (`GraftonRuntime::{find_source, list_sources, receiver}`,
  `Receiver::capture_video -> ReceivedFrame`) lives on the concrete runtime, not the trait: only
  the oracle harness needs it and a fake would be a fake oracle.
- `fake::{FakeApi, FakeRuntime, FakeSender}` behind the Cargo feature `fake`, used only by the
  output process's dev-dependency. It records frames, reports a settable receiver count and
  can hold `submit` for a set time. It never claims NDI works; tests that need NDI print
  `skipped: NDI runtime not found (searched …)` without it.

**Lanes (`noplayout-output`).**

- `Lanes` is the live lane set (`Mutex<Arc<Vec<LaneEntry>>>`); the pacer takes the `Arc` once
  per slot and `NdiState` replaces the whole vector on `ConfigureOutput` (fixed dump/counting
  lanes first, NDI lanes after). Old NDI lanes are stopped and their threads joined off the
  control thread; a stuck one is K5's business (ADR 0055).
- Each `LaneEntry` names its conversion row. The pacer converts a paint once per *distinct*
  row among the lanes (normally one; a dump beside a differently laid-out NDI output, CI only,
  makes two). A held paint whose rows no longer cover the lane set has the missing rows
  derived from an existing one (`noplayout_pixels::derive`, exact for valid premultiplied
  input), so a static graphic keeps correct pixels on a new sender without a fresh paint.
- `FrameSink::idle()` and `Lane::take(IDLE_POLL = 1 s)`: a lane with nothing queued for a
  second calls its sink's `idle`, which is where `NdiSink` polls `connection_count` while no
  frames flow; after a submit it polls if a second has passed. No other thread touches the
  `Sender`.
- K5 report state (`slow_reported`, `stuck_reported`, `stalled_at`) moved from the monitor's
  index-keyed vectors into the `Lane` itself, so a lane set that changes between ticks keeps
  its state. Behaviour and thresholds are unchanged.
- `SenderStall`/`SenderStuck` carry the **sender name** for an NDI lane (`NOPLAYOUT Main KEY`)
  and the plane (`fill`/`key`) for a dump lane as in M1, matching PLAN §4.2's
  `SenderStall{name, …}` while leaving M1's tests and the engine's dump-path handling intact.
- `pair_partial` keeps its M1 definition over the whole lane set: a slot displaced from some
  but not all lanes. With a dump beside NDI that is four lanes.

## Consequences

- The output process's NDI behaviour (pairing, backpressure accounting, slow/stuck, config
  replacement, missing runtime, Check again) is tested on the fake in CI without a runtime;
  the real runtime is exercised by `noplayout-ndi`'s loopback test and part C's oracle.
- A sender creation failure (name refused, bad rate) is an `Error` row with the error text;
  the other senders run.
- Rejected: making `Sender` generic (`NdiApi::Sender: Sender`): the output process holds the
  senders as `Box<dyn FrameSink>` already, and dynamic dispatch per frame is noise next to a
  frame copy.
