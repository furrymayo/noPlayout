# D-050 follow-up (t_10d659cd): unit and local evidence, 2026-12-07

Branch `m2/formats` off main `bbccb85`. Paths redacted to `<path>` (ADR 0112).

## 1080p50 A — attribution (kit m1-200 engine logs, 2026-12-05)

`paint margin min` from the engine's 1 Hz pacer line, median over the row's seconds:

| Row | Lead | Overhang past one period | Margin p50 | Held slots / late paints | Verdict |
|---|---|---|---|---|---|
| 1080p59.94 A | 1.25 P = 20.85 ms | 4.17 ms | 14.05 ms | 0 | pass |
| 1080p50 A | 1.25 P = 25.00 ms | 5.00 ms | 0.02 ms | 4015 / 4015 | fail (3986 events) |
| 1080p29.97 A | 1.25 P = 41.71 ms | 8.34 ms | 1.93 ms (one window early) | 0 | pass |
| 1080p25 A | 1.25 P = 50.00 ms | 10.00 ms | 3.99 ms (one window early) | 0 | pass |

Mechanism and decision: ADR 0114. The pump guard (ADR 0106) is unchanged.

## UHD — root cause (local paint-dump, `scripts/dev-oracle-run.sh A 300`, `NOPLAYOUT_SIZE=3840x2160`)

Before (main `bbccb85`): 780 frames judged, **780 unreadable, 11 700 ramp errors**. A temporary page
probe (reverted, never committed) logged the window at 3840×2160 and the graphic's slot at 1920×1080.
The cause was `renderCharacteristics` hard-coded to 1920×1080 at 59.94 in `ChannelState`. ADR 0111
amendment.

After (this branch), 780 frames each:

| Size | Rate | Unreadable | Ramp errors |
|---|---|---|---|
| 3840×2160 | 60000/1001 | 0 | 0 |
| 3840×2160 | 50/1 | 0 | 0 |
| 1920×1080 | 60000/1001 | 0 | 0 |
| 1920×1080 | 50/1 | 0 | 0 |

These local runs judge decoding only. Their repeat counts come from a shared, headless build Mac under
parallel cargo load, where timers coalesce (AGENTS.md), so they say nothing about timing. Timing is
judged on the mini by `RUN-FORMATS.command`. Engine log on the 50 Hz runs:
`begin-frame lead 1.2085 periods (24170833 ns, default: one period + 4.17 ms)`.

## Unit tests, RED (old defaults, stubs compiled) → GREEN

```
running 3 tests
test program::tests::begin_frame_lead_knob_defaults_scales_and_rejects_junk ... ok
test program::tests::default_lead_keeps_the_5994_geometry_at_every_rate ... FAILED
test hostbus::tests::load_render_characteristics_follow_the_channel_format ... FAILED
---- program::tests::default_lead_keeps_the_5994_geometry_at_every_rate stdout ----
assertion `left == right` failed: 50/1
  left: 25000000
 right: 24170833
---- hostbus::tests::load_render_characteristics_follow_the_channel_format stdout ----
assertion `left == right` failed: 1920x1080 at 50/1
  left: Object {"frameRate": Number(59.94005994005994), "resolution": Object {"height": Number(1080), "width": Number(1920)}}
 right: Object {"frameRate": Number(50.0), "resolution": Object {"height": Number(1080), "width": Number(1920)}}
test result: FAILED. 1 passed; 2 failed
```

```
running 3 tests
test program::tests::default_lead_keeps_the_5994_geometry_at_every_rate ... ok
test program::tests::begin_frame_lead_knob_defaults_scales_and_rejects_junk ... ok
test hostbus::tests::load_render_characteristics_follow_the_channel_format ... ok
test result: ok. 3 passed; 0 failed
```

Oracle at both sizes (pattern unchanged; characterization plus the 12-05 page as a negative control):

```
test tests::pattern_decodes_at_both_sizes_and_a_half_scale_page_never_reads ... ok
```
