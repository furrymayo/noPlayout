# S3: program-monitor JPEG and IPC cost at 4 channels (PLAN §7 M2 task 5, M2-D6)

Status: **one reference run read (kit m1-115, 20261203T023049Z, 1 and 4 channels); the 2-channel
row and the memory sample are in the kit, pending the next run** (`RUN-S3-AND-FAULTS.command` on
the M2 mini, Aqua). Method: ADR 0098.

## What runs

In `m2-timing.command`:

1. `noplayout-output --bench-monitor`: the real monitor helper (checkerboard composite,
   bilinear downscale to 480 × 270, JPEG q80) on a 1080p and a 2160p premultiplied source, 120
   iterations, p50 / p95 / max ms and the JPEG size. This is the tap thread's cost per tapped
   slot (every 4th slot at 59.94 → about 15 frames/s per channel).
2. 1, 2 and then 4 engines (`S3_CHANNELS`, one channel each, the Basketball on-air set, NDI
   senders on with no receiver connected), `S3_SECONDS` (default 30) of per-second `ps -o pcpu`
   summed per process class under the engines' trees: engines, output processes, renderers with
   their CEF helpers. The same samples give each class's peak resident set (`memory.rssMiBPeak`,
   MiB), the lowest kernel memory level of the window (`kern.memorystatus_level`, % available,
   0 = critical) and swap in use before and after. `loadFailures` counts on-air set loads that
   did not answer 200 (a 504 is "renderer lost before result": the load's renderer was promoted
   away under it, ADR 0062/0079). Each engine's last 1 Hz `output stats` line gives its tap's
   `monitor_sent` / `monitor_dropped` (a tap short of credits drops and counts).
3. The **second 480 × 270 stream** (the preview) has no publisher yet (the preview browser is
   M3, after D-031): its encode cost is one more bench row per tapped slot per channel on the
   standby's paints, and the results carry it as `secondStream.standIn: true` with that note
   (`TODO(M3)`), never as a measured preview.

## Knobs

`S3_SECONDS` (default 30), `S3_CHANNELS` (default `1 2 4`), `SKIP_S3=1`. The bench alone:
`bin/noplayout-output --bench-monitor`.

## Fail lines

None in PLAN for S3 itself; it informs R14 ("4 × 1080p59.94 with standbys and previews misses
the oracle row on reference hardware") and the M6 4-channel run. What to read from the
results: the output processes' CPU per channel with the tap running, whether any tap dropped
frames for want of credits over 30 s (the relay returns a credit per stored frame, ADR 0091, so
drops mean the engine's relay fell behind), and the engines' CPU at 4 channels (one engine per
channel: an upper bound for the single-engine product).

## Results

**Kit run 20261203T023049Z (M2 mini, 8 GB, Aqua, kit m1-115, 1 and 4 channels only; the full
read with the engine-log evidence is in `S1b-receiver-pacing.md` §"Reference run 2", S3).**
1 channel: outputs 56 % CPU, `slots_skipped` 1, `submit_blocked` 0, taps 0 dropped, no recovery
event. 4 channels: outputs 202 % CPU mean, every pacer skipped 82–96 slots with 61–78 blocked
sends in ~62 s (`late max` 66–111 ms), and the `bball-ticker` load stalled the active renderer's
paint 379 / 383 ms on channels 2 and 4 → K2g warm promotion → the load answered 504 (2 of 12
loads). That is CPU starvation of all four outputs, not a tap or relay defect; memory was not
sampled in that kit. Read: 4 × 1080p59.94 with 8 renderers is over this machine's line; the
2-channel row (next run) is the proposed planning number for the mini. Kits since this commit
record `loadFailures` and the memory sample per row.

**Kit run 20261203T182144Z (M2 mini, 8 GB, Aqua, kit m1-130, 1 / 2 / 4 channels, 30 s each,
no receiver connected; `m2-timing-m2mini-20261203T182144Z.json`):**

| channels | outputs CPU mean | renderers CPU | renderers RSS peak | outputs RSS peak | `memorystatus_level` before → min | swap | load failures | pacer `slots_skipped` / `late max` per engine |
|---|---|---|---|---|---|---|---|---|
| 1 | 47 % | 5 % | 1.4 GB | 255 MB | 71 → 67 | 0 | 0 | 2 / 16 ms |
| 2 | 100 % | 19 % | 2.8 GB | 514 MB | 70 → 54 | 0 | 0 | 46–49 / 300–308 ms |
| 4 | 215 % | 35 % | 4.4 GB | 971 MB | 57 → 47 | 0 | 0 | 20–28 / 54–61 ms, `submit_blocked` 3–17 |

Read: memory is not the limit at any of the three rows (no swap, `memorystatus_level` never below
47 of 100, renderer RSS ≈ 1.1 GB per channel + 0.3 GB), and this run had **0** 504s at 4 channels
where run 2 had 2 of 12 — the 504 is intermittent, a CPU-starvation symptom at the paint-stall
margin, not a memory wall. The S3 rows run under the default pacer with the page loads inside
the 30 s window and no receiver, so their pacer counters are load-phase numbers, not S1b
measurements; they still show 2 channels is where the outputs' own CPU reaches one core
(100 %) and 4 channels is over two cores with blocked sends. **D-041's planning number of 2
channels stands on this data** (Caleb, 2026-12-03); 4 is possible for a short window on
CPU/memory headroom but sits at the margin where run 2 lost renderers.

Part A's bench (`cargo bench -p noplayout-pixels`, Apple Silicon,
release): monitor 2.2 ms p50 per 1080p frame; the kit's `--bench-monitor` is the same helper
measured in the shipped output binary, so the two numbers should agree within noise.
