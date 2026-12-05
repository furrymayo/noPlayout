# 0098. S3 method: per-process CPU at 1 and 4 channels, the taps' counters from the 1 Hz stats, and `--bench-monitor` as the stand-in for the second stream

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker C (t_2d28b380), under Franky's M2-D6
- **Related:** PLAN.md §7 M2 task 5 ("Spike S3: IPC and JPEG cost at 4 channels × 2 sources"),
  §2.4a, §4.1; M2-D6 ("S3 measures the program tap's cost per channel at 4 channels, plus the
  encode cost of a second 480×270 stream, labelled as such"); ADR 0080, ADR 0091; D-031

## Context

The program tap runs in every output process (every 4th slot composited, downscaled to
480 × 270, JPEG q80, sent on the monitor socket under credits; the engine's relay keeps the
newest frame and returns a credit, so frames flow whether or not a UI client watches). The
preview tap has a route and a socket but no publisher (the preview browser is M3 after D-031).
S3 must give a cost per channel at 4 channels without a settings store (one engine per
channel) and without a second source to tap.

## Decision

1. **Tap cost at scale** = per-process CPU over a sample window with 1 and 4 channels on the
   Basketball on-air set: `ps -o pcpu` summed per process class (engines, output processes,
   renderers and their CEF helpers) under the engines' process trees, once a second for
   `S3_SECONDS` (default 30), reported as means. The taps' `monitor_sent` / `monitor_dropped`
   are read from each engine's last 1 Hz `output stats` log line (the output's `OutputStats`),
   so a tap that drops for want of credits is visible. One engine per channel is an upper
   bound for the engine column, as the M1 memory rows were.
2. **Encode cost** = `noplayout-output --bench-monitor`: 120 iterations of the real monitor
   helper (composite + bilinear downscale + JPEG) from a 1080p and a 2160p premultiplied
   source, p50 / p95 / max ms and the JPEG size, for the default `MonitorConfig`. It is the
   cost of one tapped slot on the tap thread.
3. **Second stream** = the same encode once more per tapped slot per channel, **labelled a
   stand-in** in the results (`secondStream.standIn: true`, "the preview tap has no publisher
   yet, TODO(M3)"): the preview would tap the standby's paints at the same size and cadence,
   so its encode cost is this number; its IPC cost is the program tap's. It is never reported
   as a measured preview.
4. **NDI** is on (default) during S3 with no receiver connected, as a show machine between
   receivers would be; the results say so.

## Consequences

- S3 gives the tap's marginal cost only indirectly (CPU with the tap running; there is no
  switch to run the output without it). If a later card needs the exact marginal cost, the
  output needs a `--no-monitor` knob or `MonitorConfig.every_n = 0`; not added here (output
  internals are part A's).
- When the preview browser lands (M3) the stand-in row is replaced by a measured one and this
  ADR is superseded in that part.
