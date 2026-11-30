# S3: program-monitor JPEG and IPC cost at 4 channels (PLAN §7 M2 task 5, M2-D6)

Status: **harness built; results pending the reference run** (`RUN-S3-AND-FAULTS.command` on the
M2 mini, Aqua). A local function run of the script on the dev Mac Studio only exercised the
script (its engines could not bind their first port range; moved to 18841+). Method: ADR 0098.

## What runs

In `m2-timing.command`:

1. `noplayout-output --bench-monitor`: the real monitor helper (checkerboard composite,
   bilinear downscale to 480 × 270, JPEG q80) on a 1080p and a 2160p premultiplied source, 120
   iterations, p50 / p95 / max ms and the JPEG size. This is the tap thread's cost per tapped
   slot (every 4th slot at 59.94 → about 15 frames/s per channel).
2. 1 and then 4 engines (one channel each, the Basketball on-air set, NDI senders on with no
   receiver connected), `S3_SECONDS` (default 30) of per-second `ps -o pcpu` summed per process
   class under the engines' trees: engines, output processes, renderers with their CEF helpers.
   Each engine's last 1 Hz `output stats` line gives its tap's `monitor_sent` / `monitor_dropped`
   (a tap short of credits drops and counts).
3. The **second 480 × 270 stream** (the preview) has no publisher yet (the preview browser is
   M3, after D-031): its encode cost is one more bench row per tapped slot per channel on the
   standby's paints, and the results carry it as `secondStream.standIn: true` with that note
   (`TODO(M3)`), never as a measured preview.

## Knobs

`S3_SECONDS`, `SKIP_S3=1`. The bench alone: `bin/noplayout-output --bench-monitor`.

## Fail lines

None in PLAN for S3 itself; it informs R14 ("4 × 1080p59.94 with standbys and previews misses
the oracle row on reference hardware") and the M6 4-channel run. What to read from the
results: the output processes' CPU per channel with the tap running, whether any tap dropped
frames for want of credits over 30 s (the relay returns a credit per stored frame, ADR 0091, so
drops mean the engine's relay fell behind), and the engines' CPU at 4 channels (one engine per
channel: an upper bound for the single-engine product).

## Results

Pending the reference run. Part A's bench (`cargo bench -p noplayout-pixels`, Apple Silicon,
release): monitor 2.2 ms p50 per 1080p frame; the kit's `--bench-monitor` is the same helper
measured in the shipped output binary, so the two numbers should agree within noise.
