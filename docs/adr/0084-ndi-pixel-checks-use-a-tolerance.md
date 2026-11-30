# 0084. Receiver-side pixel checks over NDI use a per-byte tolerance, never byte equality

- **Status:** proposed (accepted when Caleb approves the PR)
- **Date:** 2026-11-30
- **Deciders:** M2 worker A (t_2d28b380)
- **Related:** PLAN.md §5.5 (cells "large enough to survive NDI's compression"), §7 M2 tasks 7
  and 1; ADR 0048, ADR 0053; part C's `tests/ndi_oracle.rs`

## Context

The A5 loopback on the M2 mini (one machine, sender and receiver in one process, NDI 6.3.2)
received every frame with the exact timecode and metadata, but **no** frame came back byte for
byte: NDI's SpeedHQ codec is lossy, 4:2:2 for BGRX and 4:2:2:4 for BGRA, on loopback as on a
network. Measured on a 320×180 pattern (alpha ramp plus a moving bar, 120 frames each):

| Source | Colour error max / mean | Alpha error max | Grey deviation (|R−G|, |G−B|) |
|---|---|---|---|
| Fill+Alpha (BGRA, premultiplied) | 18 / 1.74 | 1 | – |
| FILL (BGRX, Shaped) | 6 / 0.77 | – | – |
| KEY (BGRX, R = G = B = A) | 4 / 1.20 | – | 3 |

An Unshaped FILL of the *same* pattern showed a colour error of 235 at a handful of pixels:
un-premultiplying a ramp whose red equals its alpha puts a hard red/black edge along the
alpha-zero diagonal, which chroma subsampling smears. That is a property of the test picture,
not of the path; the picture, not the tolerance, was changed.

## Decision

1. Pixel checks at an NDI receiver compare within a tolerance and **report the measured
   error**: the loopback test uses 48 per colour or alpha byte (a wrong plane, a swapped
   channel or a shifted frame is off by far more) and asserts the KEY stays grey within 8.
   Timecode, FourCC, size and metadata are still exact.
2. Test pictures sent through NDI avoid single-pixel-wide colour discontinuities that the
   codec cannot carry: the oracle's 16 × 16 cells (PLAN §5.5) already follow this; the
   loopback's FILL uses the Shaped row (the D-010 default).
3. Byte equality is checked where there is no codec: `noplayout-pixels` unit tests (all four
   rows, every `(a, c)` pair) and the output process's fake-sender tests (what is handed to
   the SDK).

## Consequences

- Part C's receiver-side oracle keeps decoding cells, not bytes; the KEY-luminance-vs-ramp
  check (±1 LSB for a ≥ 16, PLAN §5.5) should be read as a check on the *decoded cell value*
  against the LUT, with the codec's error (≤ 4 here) inside the cell's majority vote, not as
  a per-pixel bound.
- The measured errors above are the first reference numbers for "how lossy is NDI on our
  planes"; S1b/S7b will add network figures.
