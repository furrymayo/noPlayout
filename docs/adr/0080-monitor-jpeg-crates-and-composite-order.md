# 0080. Program monitor helper: `fast_image_resize` + `jpeg-encoder`, composite before downscale

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker A (t_2d28b380), under Franky's M2-D6
- **Related:** PLAN.md §2.4a (monitor thread), §3 (pins), §4.1; M2-D6; ADR 0013, ADR 0030; E-032

## Context

M2-D6 settles what the monitor tap does (every *n*-th snapshot, 16 px `#666`/`#999`
checkerboard, 480×270, JPEG q80, pure Rust, permissive licence) but not which crates do it or
in which order the steps run. PLAN §3 already pins `fast_image_resize 6.2.0` (MIT OR
Apache-2.0) and `jpeg-encoder 0.7.1` ((MIT OR Apache-2.0) AND IJG) for exactly this; neither
had been used yet. The output process's snapshots are not premultiplied BGRA in general: the
Unshaped rows carry straight colour and the FillKey rows carry alpha in a separate 1-bpp plane.

## Options considered

1. **Downscale first, then composite** at 480×270: cheaper (1/16 of the pixels to composite),
   but the downscale of straight colour with alpha needs `mul_div_alpha` and the checkerboard
   squares would be 4 px at the monitor, not the 16 px UI.md draws.
2. **Composite at source size over the checkerboard, then downscale the opaque result**
   (chosen): the checkerboard squares are 16 source pixels (what the designer specified), the
   resize is a plain opaque U8x4 pass with no alpha handling, and one `composite()` handles all
   four conversion rows (premultiplied: `src + bg·(255−a)/255`; straight:
   `(src·a + bg·(255−a))/255`).
3. `image` crate for both steps: pulls a much larger tree for no gain; rejected.

Resize filter: bilinear (`ResizeAlg::Convolution(FilterType::Bilinear)`), about half the cost
of Lanczos3 for a 4:1 monitor where ringing would only add JPEG bits.

## Decision

`noplayout_pixels::monitor::Monitor`: `composite(Planes{fill, key, premultiplied})` at source
size → `fast_image_resize` bilinear to the monitor size, alpha handling off → `jpeg-encoder`
`ColorType::Bgra` at the configured quality. Buffers (composite, small image, JPEG) are reused
per stream. Measured (Apple Silicon, release, 1080p → 480×270 q80): 2.2 ms p50, 2.3 ms max
per frame, on the monitor thread, never on the pacer.

## Consequences

- `cargo deny check` and `cargo xtask licences` pass with the two crates in the graph; the
  IJG attribution line is already in `NOTICE`.
- At 4 channels × 15 fps the program taps cost about 130 ms of CPU per second in total; S3
  (another M2 worker) measures this on the reference machine.
- The preview tap (standby renderer) is M3's; the helper is shared and already handles the
  premultiplied BGRA a CEF paint is.
