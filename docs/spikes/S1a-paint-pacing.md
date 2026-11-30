# S1a: paint-level pacing, mode A vs mode B (PLAN §5.6, M1 task 7)

Status: **harness built; first numbers provisional, not reference hardware.** Every number below
comes from the Mac Studio dev box (M4 Max, 128 GB, macOS 26.3) in a Terminal (Aqua) session,
1 minute per row. The binding runs are 10 minutes per row on the M2 Mac mini (D-020, D-021,
macOS 27.2.x). Windows and Linux timing: `pending (D-019)`.

## What runs

`m1-timing.command` (from `cargo xtask kit`; no Rust toolchain needed on the target Mac) runs,
for each of 59.94 and 50 and each of modes A and B, `scripts/dev-oracle-run.sh`: engine, output
process and the real CEF renderer play `fixtures/frame-oracle`; the output process paces with
its channel clock and selector and dumps every slot's FILL and KEY patch crops through the real
per-plane sender threads (`DumpSink`); `noplayout-oracle` decodes the dump's pixels and
timecodes and applies the §5.5 row for the mode and rate. The results JSON records the machine,
the session type (`launchctl managername`), a timer probe, and per row the oracle report; each
row's `engine.log` carries the output's 1 Hz counters.

The timer probe is how a number's provenance is checked: in the Mac Studio's Terminal session
the precise wait was 0.000 ms late at p95 and a 1 ms sleep took 1.27 ms; from the gateway shell
the same probe gave 1.5 ms and 5.0 ms (timer coalescing), and pacing from that shell fails on
the timer alone.

## Provisional results (Mac Studio, Terminal session, 1 min per row, kit `601efc8`)

| Row | Repeats | Skips | tc errors | Step errors | Lag band (limit) | Unreadable / tears / key | Pacer: held, slots skipped, late max | Row |
|---|---|---|---|---|---|---|---|---|
| A 59.94 | 3 | 3 | 1 | 6 | 33.6 ms (4.2) | 0 / 0 / 0 | 3, 1, 9.4 ms | fail |
| B 59.94 | 85 | 89 | 1 | 0 | 61.1 ms (20.9) | 0 / 0 / 0 | 83, 1, 8.8 ms | fail |
| A 50 | 2 | 1 | 1 | 1 | 40.6 ms (5.0) | 0 / 0 / 0 | 2, 1, 18.7 ms | fail |
| B 50 | 0 | 1 | 1 | 0 | 0.1 ms (25.0) | 0 / 0 / 0 | 0, 2, 25.7 ms | fail |

4,080 frames per row after warm-up. The source period was within 0.5 % in every row (16.7 ms
and 20.0 ms; Chromium coarsens rAF timestamps to 100 µs, which the step check tolerates).

## Reading

1. **The decode path is sound.** No unreadable patch, tear, KEY/FILL mismatch or ramp error in
   any row: FILL and KEY of every slot come from one paint, through the real ring and lanes.
2. **One late pacer wake per minute fails every row.** Each row has one or two slots the pacer
   woke for more than half a period late (`slots_skipped`, late max 9–26 ms), hence one timecode
   gap. The OS timer probe was clean, so this is a scheduling stall of the pacer thread under
   load. On the M2 run this decides whether the pacer needs the macOS time-constraint thread
   policy (`THREAD_TIME_CONSTRAINT_POLICY`, the Core Audio approach) instead of a QoS class
   (`TODO(M2)` in `noplayout-frames::clock`, STATUS.md).
3. **Mode A** otherwise shows 2–3 held slots a minute and a lag band of two periods: now and then
   a begin-frame's paint lands after `T_k − 1 ms`. Small, but the A row allows none.
4. **Mode B at 59.94 flaps at the 60 → 59.94 crossing.** 85 repeats and 89 skips a minute
   against the expected ~4 skips and no repeats: CEF's free-running paint times jitter by more
   than the selector's 1 ms hysteresis allowance, so near the crossing it alternates between
   holding and skipping. This is a selector finding to fix before S1b (M2): widen the hysteresis
   window to the measured jitter (PLAN §5.3 allows up to 1.5 · `P̂_src` for the band) or
   phase-lock the selection. **Mode B at 50** is clean apart from finding 2.

## Provisional mode

No row passes on this machine, so nothing is claimed. **Provisional macOS mode: A** (the
engine default), because A's failures are a handful per minute while B at 59.94 has a selector
defect. To be decided on the M2 mini's 10-minute runs; the ADR draft is
`docs/adr/0061-provisional-drive-mode.md`. Windows, Linux: `pending (D-019)`.

## Reference results: M2 Mac mini (D-020/D-021), 2026-11-28

Kit `m0-48-gdb47698`, `REFERENCE=1`, Caleb's logged-in session (`session: Aqua`), Mac14,3
(M2, 8 GB, macOS 27.2.1). Results: `docs/spikes/results/m1-timing-m2mini-20261128T191521Z.json`.
Timer probe clean: precise wait max 0.34 ms late, 1 ms sleep 1.27 ms p50.

| Row | Frames judged | Repeats | Skips | tc errors | Step errors | Lag band (limit) | Unreadable / tears / key | P̂_src (µs) | Row |
|---|---|---|---|---|---|---|---|---|---|
| A 59.94 | 18,408 of 35,964 | 15 | 8 | 5 | 10 | 205.1 ms (4.2) | 0 / 0 / 0 | 16,700 | **fail** |
| B 59.94 | 18,507 of 35,964 | 214 | 229 | 9 | 0 | 227.8 ms (20.9) | 0 / 0 / 0 | 16,700 | **fail** |
| A 50 | 15,482 of 30,000 | 16 | 11 | 9 | 5 | 240.1 ms (5.0) | 0 / 0 / 0 | 20,000 | **fail** |
| B 50 | 15,467 of 30,000 | 425 | 417 | 8 | 0 | 240.0 ms (25.0) | 0 / 0 / 0 | 20,000 | **fail** |

**S1a fails in all four rows on the reference hardware.** This is the M2 (S1b) gate risk.
Nothing here was widened.

### Lag-band diagnosis (2026-11-28, franky)

What is established:

1. **The rows were judged on about 5 minutes, not 10.** `dev-oracle-run.sh` waited at most
   300 s for `DumpComplete` and then judged the partial dump (18,408 of 35,964 frames). Fixed:
   the wait now scales with `FRAMES`, and a partial dump is logged. The verdicts don't change:
   every row already fails in the half it ran.
2. **It is not a clock-rate mismatch or the oracle's time base.** A linear fit of the lag
   against timecode (new oracle field `lagDriftPpm`) gives |slope| ≤ 40 ppm on the mini, which
   is at most 2.4 ms a minute. Both clocks are `mach_absolute_time`. Decoding is clean in every
   row (no unreadable patch, tear or KEY mismatch). P̂_src is within 0.5 %, and the 16.6/16.7 ms
   values are Chromium's 100 µs rAF coarsening, which the step check tolerates.
3. **The band is built from whole-period steps, not from jitter.** Between steps the lag stays
   within 1.5–9 ms (new field `lagBandBetweenStepsMs`). The lag moves in steps of exactly
   ± one output period. A held slot (Δn = 0) moves it up one period and a catch-up skip (Δn = 2)
   moves it down one. When holds and skips don't pair up, the offset stays: the paint-to-air
   latency has grown or shrunk by one slot and stays that way. In the reference rows,
   repeats − skips is +7, −15, +5 and +8 periods (117, 250, 100 and 160 ms). That is the same
   size as the bands (205, 228, 240 and 240 ms), with brief multi-slot holds making up the rest.
   On the Mac Studio (Aqua, provisional, 1 min) the A 59.94 band was 50 ms from 14 steps. Every
   step was ± one period or a small pair, and the band between steps was 4.65 ms.

So the lag band is a **pipeline property (renderer → ring → output selection)**, not
measurement. The pipeline depth between a begin-frame and the slot that airs it is not pinned.
A paint that misses `T_k − 1 ms` makes the selector hold. The following paints then land one
slot later each time until a skip happens. Mode B has the same ratchet with far more steps (the
crossing flap, finding 4, which the mini also shows at 50 Hz). Mode A additionally carries the
begin-frame issue jitter: CEF's `SendExternalBeginFrame()` takes no frame time, so the page's
rAF timestamp is when Chromium handled the begin-frame, not the slot time.

Still a hypothesis: the SSH-session diagnostic runs on the mini (`session: Background`, not
binding) inflate mode-A jitter about 100-fold (971 step errors a minute against 10 in 5 minutes
in Aqua). Confirming the decomposition on reference hardware needs one Aqua S1a-only run with
the new oracle fields.

Fix proposal for M2 (decision for Caleb and Rayleigh; no threshold change):

- **(a) Pin the pipeline depth in mode A.** Every begin-frame is issued for a named slot `k` at
  `T_k − lead`, and its paint carries `k`. The output airs exactly paint `k` in slot `k`. A
  late paint is a repeat followed by its own slot's paint, so a miss is a repeat-and-skip pair
  and the lag cannot ratchet.
- **(b) Real-time scheduling.** Run the renderer's begin-frame thread and the pacer under
  `THREAD_TIME_CONSTRAINT_POLICY`, as already noted at `TODO(M2)` in `noplayout-frames::clock`.
  The timer probe is clean, so the 5–9 tc errors per 5 minutes are scheduling delays, and the
  mode-A step check needs begin-frames issued within P/4.
- **(c) Mode B selector.** Hysteresis or phase-lock at the crossing (finding 4), now needed at
  50 Hz too.
- **Next measurement:** one Aqua S1a-only run on the mini, `SKIP_S7A=1 SKIP_MEMORY=1` with
  `REFERENCE=1`. That is about 45 minutes at 10 min/row, or about 6 minutes with `FRAMES=3600`
  for a quick look. The new oracle fields and the output's 1 Hz counters in `engine.log`
  (held, slots skipped, late max) attribute each step to a late paint or a late pacer wake.

## Fix (M2, part D, 2026-11-30; ADR 0085, 0086, 0087)

What changed, in the order the paint travels:

1. **Renderer, ring stamp.** `painted_at` is stamped after the 8 MB copy into the ring, right
   before publish, so the selector's guard ("complete 1 ms before `T_k`") is literally true. A
   paint stamped in time but published 1–2 ms later could make a slot hold for nothing.
2. **Renderer, begin-frame hand-off.** A due begin-frame is issued at the top of the UI loop's
   next iteration, before any other wake; two deadlines inside one long pump collapse into one
   issue. The issue lateness against the deadline, which is what the page's rAF timestamp
   jitters by (the between-steps band), is reported per second in the renderer's stats line
   (`NOPLAYOUT_RENDERER_STATS=1`: `begin-frames issued … late max … us, collapsed …`).
3. **Renderer, compositor pin (gated).** `NOPLAYOUT_CEF_PIN_FRAMES=1` adds Chromium's
   `--run-all-compositor-stages-before-draw`: each begin-frame's draw waits for its own commit.
   This is the actual pin of the pipeline depth. The mode-A ratchet is Blink's main-thread
   high-latency mode (entered on a missed main-frame deadline: every paint then carries the
   previous begin-frame's content; left when cc skips one BeginMainFrame, which the oracle sees
   as a step error with Δn = 1, not a skip), and nothing output-side can see it: the late paint
   and the next on-time paint land in the same arrival window. Off by default until the Aqua
   run has compared it (see below).
4. **Output, selection** (`noplayout-output/src/select.rs`, pure and clock-free). Mode A: the
   same sequence as before, stated as arrival windows `(T_{k−1} − 1 ms, T_k − 1 ms]` with a
   `stale` counter. Mode B: the cut-off is locked half a source period from the paints' arrival
   phase (an exact phase on the slot grid, EWMA 1/16 once per slot, snap on a coherent jump,
   one-period wrap with P/8 of hysteresis, guard rule on arrival bursts), never later than
   `T_k − 1 ms`. The 900-slot hysteresis is gone.
5. **Output and renderer, thread policy (gated).** `NOPLAYOUT_RT_POLICY=qos|tc-pacer|tc-both`
   (default `qos`, unchanged) puts the pacer and/or the begin-frame thread under macOS's
   time-constraint policy with a P/4 budget; each process logs what it got.
6. **Kit.** `S1A_VARIANTS="qos qos+pin tc-pacer+pin"` runs every S1a row per variant and records
   `variant`, `rtPolicy`, `cefPin` in the row; the per-row `engine.log` carries the pacer's 1 Hz
   selector line (`held`, `stale`, lock phase, cut-off, re-locks, bursts, policy) and the
   renderer's begin-frame lateness.

Why the ratchet cannot recur:

- **Mode B.** The flap needed a fixed cut-off that the arrival phase drifts through. The cut-off
  now moves with the phase and stays half a period from it; the only discontinuity is the
  one-period wrap, which is the declared conversion (one Δn = 2 per 1000 slots at 59.94 from
  60 Hz, none at matched rates) and is protected by hysteresis against estimator noise. The
  deterministic harness (`select_tests.rs`) shows the pre-fix rule flapping with the mini's
  signature (50/50 at the cut-off: 370 repeats / 371 skips; 60 → 59.94 with ±2 ms: 91 repeats)
  and the new rule at 0 repeats with the §5.5 B rows passing.
- **Mode A, with the pin on.** Blink cannot draw a stale tree, so a paint always carries its own
  begin-frame's content; a late paint is one hold and one catch-up (the harness's
  `mode_a_one_late_paint…`), never an offset. **With the pin off** the compositor's latency mode
  is unchanged and so is the aired sequence: the harness's
  `mode_a_compositor_latency_mode_is_the_ratchet…` keeps that fact on record (band = P, 1
  repeat, 0 skips, 1 step error, nothing stale).

What the next reference run must show (Aqua, `REFERENCE=1`, `SKIP_S7A=1 SKIP_MEMORY=1`,
`S1A_VARIANTS="qos qos+pin tc-pacer+pin"`, `FRAMES=3600` for the quick look, then 10-minute rows
for the passing variant):

| Row | Must show |
|---|---|
| B 59.94 (any variant) | 0 repeats; skips ≤ ⌈N/1000⌉ + 1, each Δn = 2, ≥ 900 apart (about 36 in 10 minutes); band ≤ 20.9 ms; `relocks` 0 after warm-up, `bursts` 0 |
| B 50 (any variant) | 0 repeats, 0 skips, band ≤ 25 ms |
| A 59.94 / A 50, `qos` | the pre-fix picture, now attributed: `lagSteps` with `dn: 1` and `|delta| ≈ P` are the compositor's latency-mode exits; `stale` 0 |
| A 59.94 / A 50, `qos+pin` | no `dn: 1` ± P lag steps; repeats == skips; band set by the renderer's begin-frame `late max` alone (the A row passes iff that stays under P/4) |
| A, `tc-pacer+pin` | as above with pacer `late max` under P/4 and `slots_skipped` 0; no new `PaintStall` or "UI thread busy" lines against `qos+pin` |

The default of the compositor pin and of the thread policy moves only on that evidence (ADR
0085, 0087), with an S7a run on the same head for the renderer change (PLAN §8.1).

## Running it on the M2 mini

`cargo xtask kit` → `target/kit/noplayout-m1-kit-aarch64-apple-darwin.tar.gz`. Copy it over,
unpack, and run `m1-timing.command` from the `noplayout` user's GUI session (Finder or
`open -a Terminal`), between shows only (about 45 minutes with the 10-minute defaults). One
results JSON and one log land in `results/<host>-<UTC time>/`. Open question for that first
run (Rayleigh, D-021): whether CEF OSR works from an SSH (non-Aqua) session; the results
record the session type either way.
