# 0070. Cases 6/7 second kill: the loop guard wins; case 8's picture check moves to M3; one engine at a time in the harness; the dump writes off the sender thread

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-28
- **Deciders:** franky (re-review t_0ff51706, rework C t_aa650fa5 of PR #2); D-025 (2) by Caleb
- **Related:** PLAN.md §2.13.1, §2.13.6, §7 M1 task 8, §7 M3, §8.1; D-015, D-024, D-025; ADR 0066, 0068

## Context

1. **Case 6 against the loop guard.** PLAN §2.13.6 case 6 asks for the second K1 "≤ 100 ms
   after `Synced`" and expects a *warm promotion*. §2.13.1's loop guard sends a promoted
   renderer that fails the same way within 10 s of its promotion to the cold path. A
   replacement is `Synced` a few seconds after the first promotion, so the case's second kill
   always lands inside the guard. ADR 0068 left the contradiction open: the harness waited out
   the guard and recorded the second kill's path without asserting it.
2. **Case 8, "a second CEF page".** §2.13.6 case 8 and §7 M1 task 8 ask that a page joining
   right after `Synced` carries the replacement's flags *and* that its picture matches the
   program. M1 has no second rendering page with a capture (preview browsers and web outputs
   are M3), so the picture half cannot be checked in M1.
3. **Harness load on macos-arm64** (D-025 (2)). The receiver cases ran a never-killed
   reference engine beside the case's engine, and a D-024 re-run started the fresh engine
   before stopping the old one. On the 3-vCPU runner that is two engines, each with an active
   and a standby renderer, and the starved host raised false K2g recoveries with no injection.
4. **Windows sender stalls with no host stall** (C1). In M1 the sender's sink is `DumpSink`,
   which created, wrote and closed one file per plane per slot inside `submit`. On the
   Windows runners that takes over 250 ms now and then: on the two runs at 6ec8a98 and 68e78f1,
   78 of 92 `SenderStall` events had no harness host-stall witness entry within ±3 s, and the
   in-memory oracle unit test `clean_dump_passes_the_mode_a_row` failed three attempts in a
   row on `SenderStall { plane: "fill", in_flight_ms: 251 }`. The stall detector (§5.4) is
   meant to see a stalled NDI sender, not the test dump's file system. The K6 on the
   `addpoints-257-warm` reference engine is a different thing: the whole host stopped (the
   witness saw 482 ms at the K6 and 1534 ms two seconds later; the renderer's Pong was late
   too), and the reference then never settled.

## Decision

1. **The loop guard wins.** Each of cases 6 and 7 runs two second-kill variants, as separate
   cases:
   - `…-immediate`: the second K1 ≤ 100 ms after the harness first sees the replacement ready
     (its proxy for `Synced`; the case fails if the kill came later, or if the replacement was
     only ready ≥ 10 s after the promotion, which would leave nothing to test). It asserts the
     **cold** path (loop guard), the flags (case 6: the timed `message` timer; case 7: none)
     and never the clock.
   - `…-after-guard`: the second K1 ≥ 10 s after the first promotion. It asserts a **warm**
     promotion with the same flags, and carries case 8.

   This deviates from §2.13.6 case 6's "warm promotion" for a kill right after `Synced`: on
   air, a renderer failing again within 10 s of its promotion goes cold, and the harness now
   says so. The flags, which are what N1 tests, are asserted on both paths.
2. **Case 8 in M1** keeps the host-bus late-join page's flag checks (`-after-guard` variants).
   The picture check ("matches the program") moves to the M3 web outputs: `TODO(M3)` in
   STATUS.md. This deviates from §2.13.6 case 8 and §7 M1 task 8 for M1 only.
3. **At most one engine at a time per conformance case.** The receiver reference engine
   renders the crops a case waits for (the score) before the case and is stopped; the case
   runs alone; the clock samples the case took are judged afterwards against a reference
   started again. A D-024 re-run stops the old engine before starting the fresh one. A clock
   sample that matches nothing in its window now prints what the slot shows: the nearest
   reference value within ±1 s and its distance in displayed units (the ±1 unit window is
   unchanged, D-015 Q1).
4. **`DumpSink` writes on its own thread** behind a bounded queue of 16 slots (≈ 267 ms at
   59.94). `submit` hands the snapshot's pixels over and returns; a queue that stays full
   blocks `submit` again, so a dump that cannot keep up still shows as a stalled sender. The
   2 s / 250 ms thresholds and the detector are unchanged. Regression test:
   `a_slow_dump_file_system_does_not_stall_the_sender` (300 ms per file, `submit` < 100 ms,
   every file written in order).
5. **A receiver reference engine that recovered is replaced** once: it is never killed, so
   a recovery on it is the host's. Its work is discarded and redone on a fresh reference; the
   first one's records are counted in the D-024 re-run summary as `<case> (reference)`. A
   second recovery fails the case.
6. **macOS CI launches the renderer bundle once before the self-test.** The self-test on
   macos-x64 failed "the renderer did not say hello within 10 s" on both runs at 68e78f1; the
   passing runs before took 7.6–11.4 s for the whole self-test, almost all of it the
   renderer's first launch of the freshly built CEF bundle (later launches in the same job:
   under 1.7 s). The EGL initialisation errors in those logs appear on passing runs too. An
   untimed warm-up launch precedes the self-test step; the renderer's 10 s hello deadline is
   unchanged.

## Consequences

- Cases 6 and 7 assert a path on every run; a regression of either the guard or the warm path
  fails. Four cases replace two (about 30 s more per lane).
- Case 8's picture half is unverified until M3.
- Clock checks need a second reference start per clock case (a few seconds). Receiver clock
  failures name the value shown, so the cause (skew, sampling across the switch slot, or the
  reference) can be told apart from the log alone.
- Dump timings move off the sender: a dump file system slower than the slot rate for more
  than 16 slots still stalls the sender. M2's `NdiSink` replaces `DumpSink` behind the same
  lanes, so on air the detector sees the NDI send, as §5.4 intends.
- A host that freezes for over a second (Windows CI) can still recycle a case's output (K6);
  D-024 re-runs that case, and now its reference too. Those re-runs stay visible in the summary.
- If macos-arm64 still fails in 2 of 3 push runs, D-025 (2) applies: Caleb chooses a larger
  runner or makes the lane informational.
