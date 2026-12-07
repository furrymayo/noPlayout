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
   (default `qos` at the time; since ADR 0109 the engine sets `tc-pacer` on macOS arm64) puts the pacer and/or the begin-frame thread under macOS's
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

## Reference run 2: M2 Mac mini, 2026-12-01, the fix under three variants

Kit `m1-39-ge8ea11e` (PR #7 head e8ea11e + test-only 3fa326b), `REFERENCE=1`, Aqua, 10 minutes
per row, `S1A_VARIANTS="qos qos+pin tc-pacer+pin"`. Results:
`docs/spikes/results/m1-timing-m2mini-20261201T111840Z.json`; the per-event attribution
(`scripts/s1a-attribute.py`, which places every oracle event on the wall clock and reads the
output's 1 Hz counters and Chromium's stderr at that second):
`docs/spikes/results/s1a-attribution-m2mini-20261201T111840Z.{json,txt}`. Timer probe clean
(precise wait p95 0.000 ms late, 1 ms sleep 1.27 ms).

| Row (limit) | qos: rep / skip / tc / step / band | qos+pin | tc-pacer+pin | 11-28 baseline |
|---|---|---|---|---|
| A 59.94 (4.2 ms) | 2 / 4 / 3 / 8 / 26.1 | 4 / 9 / 5 / 14 / 26.7 | 6 / 4 / **0** / 23 / 43.1 | 15 / 8 / 5 / 10 / 205 |
| B 59.94 (20.9) | 7 / 44 / 3 / 0 / 57.4 | 1 / 40 / 1 / 0 / 22.8 | 2 / 39 / **0** / 0 / 33.3 | 214 / 229 / 9 / 0 / 228 |
| A 50 (5.0) | 3 / 1 / 1 / 3 / 61.2 | 2 / 2 / 2 / 2 / 45.9 | 1 / 1 / **0** / 2 / 29.3 | 16 / 11 / 9 / 5 / 240 |
| B 50 (25.0) | 1 / 1 / 0 / 0 / 20.1 | 1 / 4 / 3 / 0 / 20.0 | 3 / 1 / **0** / 0 / 60.0 | 425 / 417 / 8 / 0 / 240 |

**No row passes under any variant.** Tears, key mismatches, unreadable patches: 0 everywhere.
`stale` 0 in every row (no paint aired after its window). Nothing was widened.

### Attribution (every residual event, all 12 rows)

Each event (`lagSteps`, `skipAt`) lands in the same second as the matching counter increment in
`engine.log` (`held` for a repeat, `slots_skipped` for a pacer slot skip, `superseded` for a
catch-up), so the three causes below are read, not inferred:

1. **Late pacer wake (the pacer skipped a slot).** Every `timecode` error and every dn 2 skip
   without a lag step. 1–6 per row under `qos` and `qos+pin` (pacer `late max` 10–21 ms, over
   P/2). **Under `tc-pacer`: 0 in all four rows, `late max` 0–9 µs.** ADR 0087's variant
   resolves this cause on the mini; what ADR 0071 saw on 3-vCPU runners does not recur on 8
   cores (no `PaintStall`, no "UI thread busy" line in any tc-pacer row).
2. **Compositor latency mode (the ratchet).** `qos` A rows show it (A 59.94 frames 94→97:
   hold, then a dn 1 step of −P = step error, the ADR 0085 signature). **No `+pin` row has a
   dn 1 ±P step**; with the pin every hold is followed within 1–2 frames by its catch-up skip and
   the band stops accumulating (between-steps band 2.5–8.7 ms, p01–p99 1.5–1.6 ms). Resolved
   as ADR 0085 §4 predicted.
3. **Renderer stalls (everything else, both modes, every variant).** Repeats are paint stalls
   of 1–4 slots (dn 2–4 catch-ups: 33–60 ms without a paint); mode-A step errors are sub-period
   `dn 1` steps in ± pairs of 4.5–10 ms, the begin-frame issued late on the renderer's UI thread
   (the rAF timestamp carries the issue time, ADR 0085 §3). Their timing is the finding:
   - **t+179.5 s in all 12 rows**, log-confirmed: both browser processes (active and standby)
     start Chromium's `on_device_model` service at that moment
     (`services/on_device_model/ml/gpu_blocklist.cc: Unable to get gpu adapter`, then
     `service_client.cc: Unexpected on_device_model service disconnect`). A 59.94 `qos+pin`
     loses 2 holds and 4 step errors to it, `tc-pacer+pin` a step error, B 59.94 `qos` 2 holds.
   - **t+29.8 s in 10 of 12 rows** and **t+4.8 s** (right after the 2 s warm-up): Chromium's
     deferred start-up work. The renderer's cache directory fills with `Safe Browsing`,
     `component_crx_cache`, `OptimizationHints`, `OptimizationGuideModelsManifest`,
     `PKIMetadata`, `WidevineCdm`, `FirstPartySetsPreloaded`… during the row: CEF 156 runs the
     Chrome runtime, and the renderer passes none of the switches that turn Chrome's background
     services off (`--disable-background-networking`, `--disable-component-update`, …; today it
     passes `no-startup-window`, `noerrdialogs`, `hide-crash-restore-bubble`, `use-mock-keychain`
     and the pin).
   - The scattered rest sits mostly on a 30 s cadence (119.5, 269.5, 359.7, 419.6, 479.5 s)
     plus a few singles (115.7, 147.4, 535.7, 595.8 s). Not attributed yet: the kit ran without
     `NOPLAYOUT_RENDERER_STATS`, so the renderer's own begin-frame lateness line is absent.
   - **Mode B shows no selector fault.** `relocks` 0–1 (one at start-up), `bursts` 0–2, `stale`
     0; the conversion skips at 59.94 run at a steady ~960-slot cadence (37–38 per row against
     the row's limit of 38); every extra skip is a stall catch-up (dn 3–4) or a pacer slot skip.
     The B rows fail only on the stalls (repeats) and, at 59.94, on the skips those add.

### Per-row cause table, three causes (card t_51adeb86)

The same events in the three causes the card names, one cause per event, regenerated by
`scripts/s1a-causes.py docs/spikes/results/s1a-attribution-m2mini-20261201T111840Z.json --md`
(stdlib; bucket rule = `scripts/s1b-causes.py`'s `bucket()`, so S1a and S1b use one rule):

- **(a) late paint**, CEF OSR side, split by evidence: **a1** the paint missed the output's
  cut-off (a held slot, its catch-up skip, compositor latency-mode entry/exit); **a2** the paint
  was on time (dn 1: the content advanced exactly one frame per slot, no slot held or skipped)
  but its begin-frame was issued late on the renderer UI thread, so the rAF stamp, and with it
  the lag, steps by a sub-period amount.
- **(b) late pacer wake**: the pacer skipped a slot. The next frame enters with a two-period
  timecode step (the oracle's `timecode` error, a dn ≥ 2 skip excluded from lag).
- **(c) mode-B selector**: a declared 60→59.94 conversion skip, a relock or a stale air.

Evidence checks per event (the script fails an event that doesn't pass): a1 repeat = `held`
grew in the 1 Hz interval containing the event; b = `slots_skipped` grew in that interval;
c = dn 2 skip of exactly −P, `superseded` grew and `held` did not; a2 = dn 1. Counter budget:
events whose intervals overlap are pooled, and a pool fails if more events claim `held` or
`slots_skipped` than the counter grew. Reconciliation: repeat and skip events equal the oracle's
`repeats` and `skips`, and (b) events equal `timecode`, in every row.
**Tie-break**, if a cause string matched more than one cause: pipeline order, earliest wins
(paint → selector → pacer). It never fired (multi-match 0).

| row | oracle rep/skip/tc/step | events | (a) late paint a1+a2 | (b) late pacer wake | (c) mode-B selector | unclassified | evidence checks | reconciled |
|---|---|---|---|---|---|---|---|---|
| A 59.94 qos | 2/4/3/8 | 13 | 10 (4+6) | 3 | 0 | 0 | 13/13 | yes |
| B 59.94 qos | 7/44/3/0 | 51 | 10 (10+0) | 3 | 38 | 0 | 51/51 | yes |
| A 50 qos | 3/1/1/3 | 7 | 6 (3+3) | 1 | 0 | 0 | 7/7 | yes |
| B 50 qos | 1/1/0/0 | 2 | 2 (2+0) | 0 | 0 | 0 | 2/2 | yes |
| A 59.94 qos+pin | 4/9/5/14 | 24 | 19 (8+11) | 5 | 0 | 0 | 24/24 | yes |
| B 59.94 qos+pin | 1/40/1/0 | 41 | 2 (2+0) | 1 | 38 | 0 | 41/41 | yes |
| A 50 qos+pin | 2/2/2/2 | 6 | 4 (2+2) | 2 | 0 | 0 | 6/6 | yes |
| B 50 qos+pin | 1/4/3/0 | 5 | 2 (2+0) | 3 | 0 | 0 | 5/5 | yes |
| A 59.94 tc-pacer+pin | 6/4/0/23 | 30 | 30 (10+20) | 0 | 0 | 0 | 30/30 | yes |
| B 59.94 tc-pacer+pin | 2/39/0/0 | 41 | 3 (3+0) | 0 | 38 | 0 | 41/41 | yes |
| A 50 tc-pacer+pin | 1/1/0/2 | 4 | 4 (2+2) | 0 | 0 | 0 | 4/4 | yes |
| B 50 tc-pacer+pin | 3/1/0/0 | 4 | 4 (4+0) | 0 | 0 | 0 | 4/4 | yes |
| **total** | | **228** | **96** (52+44) | **18** | **114** | **0** | 228/228 | multi-match 0 |

(Step errors overlap the other columns: a catch-up skip whose Δ isn't exactly −P is also a step
error, so `step` isn't a sum of event kinds.) The same script on run 3
(`…20261201T202253Z`) gives 106 events = 30 (a) + 0 (b) + 76 (c), 0 unclassified, and on the
S1b run 1 rows (`s1b-attribution-…20261202T170349Z`) 90 = 48 + 4 + 38, 0 unclassified, all
checks passing.

**Distributions** (from the same output):

- **(a1) paint stalls**, by the catch-up skip's dn (slots without a new paint + 1): 18 catch-ups,
  dn 2 ×13, dn 3 ×3, dn 4 ×2, so 1–3 output periods with no paint (17–50 ms at 59.94).
- **(a2) late begin-frame issue**, |lag step|: 44 steps, min 4.5, p50 6.5, p90 9.4 ms, against
  the row's P/4 = 4.2 ms at 59.94. The two 40 ms entries are A 50 at t+29.8–29.9 s, where the lag
  recovers right after a 2-slot paint stall in the same 100 ms; same stall, same cause (a).
- **(b) pacer wake**: per-wake lateness is not logged (the 1 Hz line carries only the running
  `late max`), so wake-latency percentiles cannot be computed from this run. What the data
  bounds: `qos`/`qos+pin` running max 10.1–21.0 ms per row (start-up wakes included; at least
  one wake past P/2 in each row), and
  `tc-pacer+pin` running max **0–9 µs in all four rows**, which bounds every wake of those rows.
  Engine-log check (the row logs kept off-repo with card t_39294c1e, by hand): every
  `slots_skipped` increment inside the judged window is
  exactly one (b) event and vice versa; the 0–3 other increments per row all land before
  t+0.4 s, before the judged window opens (t+2.0 s at 59.94, t+2.4 s at 50).
- **(c) conversion-skip spacing**: 111 gaps, min 881, p50 961, mean 961, max 1001 slots (ideal
  1001 at 60.000 Hz paints; 961 ⇒ the page's rAF runs ~60.003 Hz, as S1b run 1 measured). 38 per
  row, at the limit (38) in every B 59.94 row.
- **When**: (a1) start (t < 6 s) 6, t+29–30 s 18, t+179–180 s 7, elsewhere 21; (a2) 1 / 7 / 4 /
  32; (b) all 18 elsewhere (no time pattern: a scheduler wake, not a browser task).

**Representative evidence** (`s1a-attribution-m2mini-20261201T111840Z.txt`, A/B 59.94 `qos`):

```
(b)  @ 21648 t+ 363.2s skip (dn ≥ 2) with no lag step
         frame entered by a wrong tc step (excluded from lag): pacer slot skipped = late pacer wake
         held[] sup[(-0.9, 0.3, 1)] skp[(-0.9, 0.3, 1)]          <- slots_skipped +1 that second
(a1) @ 17822 t+ 299.3s repeat (+P, slot held)  Δ 16.68 dn=0
         late paint, caught up by a dn 2 skip at 17823 (hold+skip pair)
         held[(-0.9, 0.2, 1)] sup[] skp[]                         <- held +1, pacer on time
(a2) @  1637 t+  29.3s sub-period step, dn 1  Δ -6.42
         begin-frame issued late on the renderer UI thread (rAF timestamp jitter 6.4 ms)
         held[] sup[] skp[]                                       <- no output counter moved
(c)  @   288 t+   6.8s skip (dn 2, −P)  Δ -16.62 dn=2              (B 59.94 qos)
         declared 60→59.94 conversion skip
         held[(-3.1, -2.0, 2)] sup[(-3.1, -2.0, 2), (-0.8, 0.3, 1)] skp[]   <- superseded +1, no hold that second
```

**Instrumentation this run lacked** (no event is left unclassified, but these limit the
distributions): (1) per-wake pacer lateness (p50/p99/max per 1 Hz line, reset each line) — only
the running max exists, so (b) has bounds, not percentiles; (2) the paint's arrival margin
against the output's cut-off per slot — (a1) lateness is known only in whole periods from the
catch-up dn; (3) the renderer's begin-frame lateness lines (`NOPLAYOUT_RENDERER_STATS`) were off
in this kit; ADR 0102 turned them on from run 3, which is how run 3's (a) events are tied to
named UI-thread stalls.

**Dominant causes and the step each got** (written after the fact: run 3, S1b run 1 and D-038
followed this run; listed so the run-2 table and the actions taken read together):

- **(c) 114 of 228** is by design (the declared conversion), at the limit, no selector fault.
  No fix; mode B at 59.94 is not the chosen mode (D-038).
- **(a) 96** is the dominant fault. Action taken: ADR 0102 (Chromium background services off;
  the t+179.5 s `on_device_model` launch gone from the oracle in run 3) and the SegmentationPlatform
  switch (the ~30 s maintenance task, 12fa36a). Run 3: 30 (a) events in 8 rows; every A-row
  event and 28 of the 30 inside t+60 s (the other two: one hold + catch-up pair at t+599.8 s in
  B 59.94 `tc-pacer`; the run-3 section's "every residual event … inside t+60 s" holds for the
  A rows only). Still open: S1b run 1 shows the ~29 s cluster in all five A rows with that switch in
  place, so it isn't the whole 30 s event. Proposed experiment: a Chromium startup trace on the
  mini (Aqua, `NOPLAYOUT_CEF_EXTRA_SWITCHES` with `--trace-startup`; in the kit since 2026-12-03 as
  `RUN-TRACE.command`: two 230 s A 59.94 rows under `tc-pacer+pin`, read with
  `scripts/trace-tasks.py`) to name the rest, plus the pump-guard A/B already in the kit
  (`tc-pacer+pin+guard`). Add instrumentation
  (2) above before that run so (a1) margins come back in ms.
- **(b) 18** is solved by the `tc-pacer` variant: 0 in the four `tc-pacer+pin` rows here, 0 in
  all eight run-3 rows; all 4 S1b run-1 (b) events are in rows that ran `qos`. The kit's S1b
  default is now `tc-pacer+pin`; RUN-ALL on that kit confirms it at the receiver. Add
  instrumentation (1) so the next run reports wake percentiles, not only a max. No
  default-variant ADR is written on these numbers (card rule).
- Zero-repeat mode-A bar: this run alone did not show it unreachable (the dominant cause had
  untried mitigations). Caleb ruled PLAN §5.6 on run 3 (D-038, "cap 3, keep zero").

### What this does and does not say

- The pacer and the selector are not in the residual. What remains is the renderer process's
  UI thread being busy for 5–60 ms at moments that are Chromium's, not the page's.
- It does **not** yet say that CEF OSR on this hardware cannot meet the mode-A row: the dominant
  residual has a specific, standard, untried mitigation (the switches above), and the renderer's
  lateness line was off. The next run decides that question; PLAN §5.6's fallback is Caleb's
  call if the A rows still show scattered UI-thread stalls after it.
- No default-variant decision is taken on these numbers (ADR 0085 §Decision rule, ADR 0087 §4).

### Next run (proposed)

Same head as the switches (`docs/adr/0102-renderer-chromium-background-services-off.md`) and
the renderer stats in the kit, Aqua, `REFERENCE=1`, `S1A_VARIANTS="tc-pacer+pin tc-pacer"`
(8 rows, about 1 h 25): the pacer is clean in both, so the pin is compared on/off without the
pacer confound. The kit command line, from the unpacked kit in the `noplayout` user's GUI
session:

```
S1A_VARIANTS="tc-pacer+pin tc-pacer" REFERENCE=1 SKIP_S7A=1 SKIP_MEMORY=1 m1-timing.command
```

In the kit that is `RUN-S1A.command` (those are now its defaults), followed by `RUN-S7A.command`
(S7a on the same head, about 55 min: PLAN §8.1 asks for it with a renderer change).

Must show: `slots_skipped` 0 and `timecode` 0 in every row (as in this run); no event at
t+179.5 s or t+29.8 s; the renderer's `begin-frames … late max` line under P/4 in the seconds
the oracle flags, or the stall named by the Chromium stderr line beside it. The rows' `engine.log`
now carries the renderer's `late begin-frame` lines and its stamped 1 Hz line, and
`scripts/s1a-attribute.py` lists them per row (`renderer_late`) and per event
(`renderer_late_within_1_5s`) beside `chromium_stderr_within_1_5s`.

## Reference run 3: M2 Mac mini, 2026-12-01, ADR 0102 switches, pin on/off

Kit `m1-62-ga9d89a2` (PR #7 head a9d89a2), `RUN-S1A.command` (= `REFERENCE=1`,
`S1A_VARIANTS="tc-pacer+pin tc-pacer"`), Aqua, 10 minutes per row, 8 rows. Results
`results/m1-timing-m2mini-20261201T202253Z.{json,log}`, attribution
`results/s1a-attribution-m2mini-20261201T202253Z.{json,txt}`. S7a on the same kit, straight
after: `results/s7a-m2mini-20261201T221040Z.json`, pass (all 7 kinds 20/20 on the intended
path, 0 errors; K1 max 28 ms, K2 27, K2g 382, K3a 558, K4 811, cold 364; 18/18 functional
cases; static scene 600 s, 0 recoveries).

| row | variant | repeats | skips | step errors | band / limit (ms) | timecode | result |
|---|---|---|---|---|---|---|---|
| A 59.94 | tc-pacer+pin | 3 | 0 | 7 | 40.0 / 4.2 | 0 | fail |
| A 59.94 | tc-pacer | 1 | 0 | 0 | 18.4 / 4.2 | 0 | fail |
| A 50 | tc-pacer+pin | **0** | **0** | **0** | **2.1 / 5.0** | 0 | **pass** |
| A 50 | tc-pacer | 3 | 0 | 1 | 60.1 / 5.0 | 0 | fail |
| B 59.94 | tc-pacer+pin | 1 | 39 | 0 | 19.5 / 20.9 | 0 | fail (repeats, skips) |
| B 59.94 | tc-pacer | 4 | 40 | 0 | 53.6 / 20.9 | 0 | fail |
| B 50 | tc-pacer+pin | 3 | 1 | 0 | 60.0 / 25.0 | 0 | fail |
| B 50 | tc-pacer | 2 | 1 | 0 | 40.1 / 25.0 | 0 | fail |

Against run 2 (`qos`/`qos+pin`/`tc-pacer+pin`, 12 rows, no pass) and the 11-28 baseline
(mode A 59.94: 15 repeats, 8 skips, 205 ms band): `slots_skipped` 0 and `timecode` 0 in all 8
rows (pacer: solved, as run 2 said), the latency-mode ratchet absent in every row (pin on or
off: `tc-pacer` alone also shows no ±P ratchet now; the `qos` rows were the ones that had it),
`on_device_model` 0 lines in every engine.log (ADR 0102's main target, gone), and the first
clean mode-A row of the series.

### Attribution (every residual event, all 8 rows)

Same method as run 2 (`scripts/s1a-attribute.py`, the output's 1 Hz counters and the
renderer's stamped late-begin-frame lines on each row's clock). Every event is a renderer
stall; the output and the selector contribute nothing:

- **When.** Oracle events, row-relative, all 8 rows: t+4.0 s (2 rows, right after warm-up),
  t+11.3 s (1), t+17.3–17.4 s (1), **t+27.3–29.9 s (6 of 8 rows)**, t+59.6 s (1), and one
  hold at t+599.8 s (the row's last second, B 59.94 `tc-pacer`). **Nothing else: in 7 of 8 rows
  there is no event of any kind after t+60 s**, in the 8th none between t+30 s and t+599 s.
  Across the four mode-A rows that is 36 of 40 minutes with 0 repeats, 0 skips, 0 step errors,
  and the only clean 10-minute row is the one whose start-up stalls happened to miss a slot
  boundary (A 50 `tc-pacer+pin`: late begin-frames of 5–9 ms at t−0.2…0 s, nothing at 29.8 s).
- **t+29.8 s** (the cluster): the renderer logs 2–3 begin-frames 7–8 ms late within 300 ms
  (A 59.94 +pin: +7.2 ms @29.5 s, +7.0 and +7.8 ms @29.8 s) and the output a 1–2-slot hold with a
  dn 3–4 catch-up: a paint stall, i.e. the UI thread was held through a whole frame, not only
  woken late. In the B rows it is the same stall as a hold+skip pair. It happens in both variants
  and both rates, so it is not the pin and not the pacer; it is the renderer's UI thread, ~30 s
  after the browser process started (Chromium's deferred start-up work; the exact task is not
  named yet — the browser stderr is silent here, which is what the trace below is for).
- **t+179.6 s**: with ADR 0102 the `on_device_model` launch is gone from every log and so is the
  oracle event that went with it in run 2 (all 12 rows there). A single 5–10 ms late begin-frame
  is still logged at t+179.6–179.8 s in 4 of 4 A rows, now absorbed (no hold, no step).
- **The 15 s cadence.** The A rows log one 5–11 ms late begin-frame every 15 s (t+44.8, 59.8,
  74.8, 89.8, 104.8 … at 50; 59.6, 74.6, 89.6, 104.6, 119.5 … at 59.94), through the whole row.
  None of them produces an oracle event after t+60 s: a single late issue of ≤ 11 ms is absorbed
  by the slot; only the ~30 s cluster (several in a row plus a stalled paint) is not. The source
  is periodic browser-process work (not named yet; same trace).
- **Mode B skips ≈ 40 at 59.94 are not a rate-matching defect.** 38 of the 39/40 are the
  declared 60→59.94 conversion skips (one every ~1,000 slots; the row limit is 38 and the
  selector shows relocks 0, stale 0, a steady lock); the 1–2 over the limit are the catch-up
  skips paired with the start-up holds above. With those holds gone the B rows at 59.94 sit at
  the limit, and the B rows at 50 (skips 1, the hold's pair) pass on skips already.
- **Mode B shows no late begin-frames at all** because in mode B the renderer is not
  externally begin-frame driven (`external_begin_frame_enabled` only in mode A); its stalls show
  only as holds at the output. Same stalls, different instrument.

### What this says

- The residual is a **start-up transient of the browser process**, not a steady-state limit:
  after t+60 s mode A ran 36 minutes without a single repeat on this hardware, at both rates,
  with and without the pin. It does not support the "CEF OSR on the mini can't meet the
  zero-repeat bar" reading (PLAN §5.6 fallback); it says the renderer must not be judged, or
  put on air, in its first minute.
- The remaining 5–11 ms periodic lateness is real but absorbed; it is the margin, not a
  failure. It is still worth naming (trace) because it bounds how much page work fits in a slot.
- No threshold is changed and no default variant is chosen on these numbers (ADR 0085
  §Decision rule). `tc-pacer+pin` and `tc-pacer` differ by one event in the A rows (one
  start-up stall each side); the pin decision waits for a run without the transient.

### Proposed next step (Caleb's call; written up as the 2026-12-01 memo on the card)

1. **Settle gate (recommended).** The engine treats a renderer as settled 60 s after its
   `PageLoaded`; the kit's S1a rows start the judged window after that settle (the
   10-minute judged window and every threshold stay as they are). On air the renderer has been
   up for minutes before the first take, and a promoted standby was launched at the previous
   promotion, so the transient only reaches air on a cold start (already a recovery, with its own
   accepted disturbance; S7a). This changes *when* S1a judges, not *what*, which is why it is
   Caleb's decision and not taken here.
2. **Name the ~30 s and 15 s tasks** with Chromium's own trace (`NOPLAYOUT_CEF_EXTRA_SWITCHES`
   carries `--trace-startup=…`, diagnostics only, logged on the startup line as `(extra)`), on
   the dev box from the Aqua Terminal. Then switch/pref them off if a switch exists, as ADR 0102
   did for the 180 s task. Unknown payoff, one mini run per attempt; runs alongside 1.
3. **Trace which it was** on each late begin-frame: the line now also carries how long the last
   `cef.pump()` took (`pump N ms ago took M us`) and the 1 Hz line a `pump max`: a late issue
   with a long pump was held by a Chromium task on the UI thread; a late issue with a short pump
   was the thread not being scheduled (the two need different fixes).

Not proposed: widening any threshold, or declaring §5.6 on these numbers.

## D-038 (Caleb, 2026-12-01): "cap 3, keep zero" — and what run 3's repeats are

Caleb's ruling on §5.6 / R1 for 1080p59.94 (`docs/01-decisions.md` D-038): first-air bar for
mode A at 59.94 on macOS arm64 is 0 skips, 0 timecode errors, 0 tears or key mismatches and
**≤ 3 single-frame repeats per 10-minute run, each logged with its cause**; it must hold at the
receiver (S1b) too; the lag band is not relaxed; status "partial"; zero stays the target
(CEF #4311 or another fix); mode B at 59.94 is not chosen. Conditional on the repeats being
CEF's, not the engine's. ADR 0104 carries the implementation; the facts, from run 3:

**Every mode-A repeat is CEF's** (`scripts/s1a-attribute.py`, D-038 ledger in
`results/s1a-attribution-m2mini-20261201T202253Z.txt`; method in ADR 0104):

| row | repeat | class | renderer stats / lines on the row's clock |
|---|---|---|---|
| A 59.94 `tc-pacer+pin` | 918 (t+17.3 s) | cef-paint-miss | t+16.6 s: begin-frames issued 60, paints 59, late max 523 µs |
| A 59.94 `tc-pacer+pin` | 1668, 1669 (t+29.8 s) | cef-ui-thread-stall | late begin-frames +7154 µs @29.5 s, +7039 / +7847 µs @29.8 s; 2-slot hold, dn 3 |
| A 59.94 `tc-pacer` | 117 (t+4.0 s) | cef-paint-miss | t+3.7 s: issued 60, paints 59, late max 1513 µs |
| A 50 `tc-pacer` | 78 (t+4.0 s); 1369, 1370 (t+29.8 s) | cef-paint-miss | t+3.7 s: issued 50, paints 49; t+29.7 s: issued 50, paints 48 |

"Paint miss": the engine's begin-frame thread raised the slot on time and the UI thread issued
it on time (`late max` ≤ 1.5 ms), and Chromium's compositor produced no frame for it. "UI-thread
stall": the begin-frame was issued 7–8 ms late by the browser UI thread. In every event the
output's own counters are clean (`slots_skipped` 0, `late_max` 0–2 µs, `stale` 0). The 7 step
errors of the `+pin` row are the same t+29.5–29.9 s stall seen through the page's stamp (a late
begin-frame carries a late `rAF` timestamp: ±6.6, −7.3, −26.1 ms at dn 1) plus the latency-mode
exit after the hold at 918; the one at t+59.6 s is the 15 s periodic late issue. **No engine
defect; nothing to fix on the engine side; the zero bar for an engine cause is met.**

**The ~30 s task is named.** Chromium's own trace of a dev-box row (`--trace-startup`, Perfetto
`TraceProcessor`, browser UI thread `CrBrowserMain`): the only task over 4 ms in 4 minutes is
`segmentation_platform … StorageService::ExecuteDatabaseMaintenanceTasks` (posted +30 s at
browser start; 9.7 ms at t+30.098 s); the other 5,318 tasks have p50 1.25 ms / p90 1.43 ms.
`SegmentationPlatformFeature` is in ADR 0102's disabled list, **but the mini traces of 2026-12-03
show the task still running with that switch on the command line** (ADR 0104 §Correction
2026-12-04; S1b doc §"Reference run 4"): the switch is inert on CEF 156. **Resolved 2026-12-04:**
`SegmentationPlatformFeature` is the C++ identifier, the registered feature name is
`SegmentationPlatform` (3-argument `BASE_FEATURE`), and an unknown name is ignored without a word
(Robin, `2026-12-03-chromium156-segmentation-platform-disable.md`). The list now carries
`SegmentationPlatform,SegmentationPlatformUkmEngine`. Dev-box before/after, same box, 45 s A 59.94
rows, `scripts/trace-tasks.py` counting every slice posted from a `segmentation_platform/` source
on any thread: kit `m1-150` (old name) **29 slices** (`InitDatabase` t+0.05 s … the 8.6 ms
`ExecuteDatabaseMaintenanceTasks` at t+30.13 s, the row's one late begin-frame at launch+29.7 s
on it); build with the registered names, 150 s row (covers the t+120 s UKM cleanup): **0 slices**,
and the browser UI thread's only tasks over 3 ms in 150 s are two mojo `simple_watcher.cc:Notify`
(3.3 / 3.0 ms, t+0.06 / 95.3 s) — nothing at t+30 s (`results/trace-devbox-20261204T05*-tasks.txt`;
the rows themselves are not evidence: no NDI runtime on the dev box). The mini confirms it on
its next traced or S1b row.
The 15 s cadence of 5–8 ms
late issues is not a task: each sits on a `cef.pump()` that took 10.0 ms, the message pump's
idle wait on macOS (`pump max` on the 1 Hz line; one second in four). A **pump guard**
(`NOPLAYOUT_CEF_PUMP_GUARD_US`, kit token `+guard`, ADR 0104) keeps the pump off the
begin-frame deadline; dev-box A/B rows (not isolated, indicative) took the late begin-frames to
0 but introduced hold+skip pairs of a new kind (a deferred pump also defers paint delivery), so
it ships **off**; the mini meets D-038 without it.

**The lag band (18.4 / 40.0 ms against 4.2) is the repeats measured a second way.** Band =
max − min of (output timecode − paint stamp); steady mode A is 1.6–2.1 ms (A 50 `+pin` 2.1;
p01–p99 1.58–1.6 in all four A rows). One repeat is one sample +P (16.68 ms): 18.4 = P +
jitter; 40.0 = 2P + jitter (the back-to-back pair at 1668–1669, a 33 ms hold). Between steps
the same rows are 5.0–5.5 ms, detrended 1.6 ms. For keyed graphics: fill and key move together
(key mismatch 0), steady fill-to-air latency unchanged, each allowed repeat is a one-frame
freeze of the graphic and a jump (a hitch on a crawl or animation; nothing on a static lower
third); no added latency, no fill/key offset, no tear. **Consequence to know:** as the band is
defined, an A 59.94 row with 1–3 allowed repeats passes `repeats` and still fails `lagBand`
(and `stepErrors` of the sub-period kind) on the same events; "partial (D-038)" is read from
`repeats`/`repeatCap`/`partial` with `lagBandBetweenStepsMs` beside `lagBandMs`. Judging the
band between steps for that row would make the checks agree; it is a change to the band, so it
is Caleb's and not made here.

**Mode B at 59.94: 39–40 skips = the rate conversion.** 36,444 judged slots × (1 − 59.94/60)
= 36.4 declared skips (judge limit `ceil(36444/1000) + 1` = 38; one every ~1,000 slots,
`relocks` 0, `stale` 0), plus 1–2 catch-up skips paired with the t+29.8 s holds (3 and 4 in
the two rows; with the 30 s task off they sit at the limit). Not a rate-matching defect; not
chosen (D-038).

**Judge.** `noplayout-oracle` applies D-038 as `RepeatBar::D038FirstAir` for a first-air
judgment (`NOPLAYOUT_ORACLE_FIRST_AIR=1`, exported by the kit for its S1a and S1b rows only) of
mode A at 60000/1001 when the judge runs on macOS arm64, `RepeatBar::Zero` otherwise (every
fault-detector test and the kit's fault check keep zero): 3 repeats per
started block of 35,964 judged slots (`repeatCap` in the report; `repeatAt` lists them;
`partial` = pass with repeats > 0). Same code at the NDI receiver (S1b). Every other check
is unchanged.

## Running it on the M2 mini

`cargo xtask kit` → `target/kit/noplayout-m1-kit-aarch64-apple-darwin.tar.gz`. Copy it over,
unpack, and run `m1-timing.command` from the `noplayout` user's GUI session (Finder or
`open -a Terminal`), between shows only (about 45 minutes with the 10-minute defaults). One
results JSON and one log land in `results/<host>-<UTC time>/`. Open question for that first
run (Rayleigh, D-021): whether CEF OSR works from an SSH (non-Aqua) session; the results
record the session type either way.
