//! Pixel work shared by the output process and the tests: the one conversion per slot from
//! CEF's premultiplied BGRA into the NDI planes (E-009, M2-D1), the KEY expansion for the wire
//! (M2-D1), and the program monitor helper (checkerboard + downscale + JPEG; E-013, E-030,
//! M2-D6).
//!
//! Everything here is pure CPU work on byte slices: no SDK, no I/O, no threads except the
//! optional split in [`convert`], so the output process's pacer can call it and the tests can
//! check every `(a, c)` pair exhaustively.
// TODO(M2): the test-pattern math (PLAN §2.10.3) lives with the test-pattern graphic (another
// M2 worker); nothing of it is needed here yet. (STATUS.md)

pub mod monitor;

use std::sync::OnceLock;

/// Key and fill mode (mirrors `noplayout_proto::NdiLayout`; kept separate so this crate stays
/// free of the control protocol).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// One BGRA plane carrying the alpha.
    FillAlpha,
    /// A BGRX FILL plane and a 1-bpp KEY plane.
    FillKey,
}

/// Fill colour encoding (mirrors `noplayout_proto::FillType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillType {
    /// Premultiplied: RGB as CEF painted it.
    Shaped,
    /// Straight: RGB un-premultiplied.
    Unshaped,
}

/// One slot's planes, converted once (M2-D1).
///
/// `fill` is BGRA, 4 bytes per pixel, tightly packed (`width * height * 4`). Under
/// [`Layout::FillAlpha`] its 4th byte is the rendered alpha and `key` is `None`; under
/// [`Layout::FillKey`] the 4th byte is 255 (BGRX on the wire) and `key` holds the alpha,
/// one byte per pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    pub fill: Vec<u8>,
    pub key: Option<Vec<u8>>,
}

/// From this many pixels on, the un-premultiplying rows split over two threads (ADR 0081).
/// Measured on Apple Silicon (`cargo bench -p noplayout-pixels`, release): at 1080p one thread
/// takes 1.3–1.4 ms p50 (budget 3 ms) and the split 0.7–0.8 ms p50 but with a worse tail
/// (max 2.4 ms against 1.5 ms: the helper thread is spawned per frame at normal priority),
/// so 1080p stays on the elevated pacer thread; at 2160p one thread takes 5–6 ms and the
/// split 2.7–3.5 ms, so the split is used.
pub const SPLIT_PIXELS: usize = 1920 * 1080 + 1;

/// `c' = min(255, round(c·255/a))` for `a > 0` (round half up), 0 at `a = 0`, as a 64 KiB
/// `[a][c]` table (M2-D1, PLAN §2.10.1).
pub fn unpremultiply_lut() -> &'static [[u8; 256]; 256] {
    static LUT: OnceLock<Box<[[u8; 256]; 256]>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = Box::new([[0u8; 256]; 256]);
        for a in 1..256u32 {
            for c in 0..256u32 {
                t[a as usize][c as usize] = ((c * 255 + a / 2) / a).min(255) as u8;
            }
        }
        t
    })
}

/// The reference formula the LUT is built from: `min(255, (c·255 + a/2) / a)`, 0 when `a = 0`.
pub fn unpremultiply_ref(c: u8, a: u8) -> u8 {
    let (c, a) = (u32::from(c), u32::from(a));
    match a {
        0 => 0,
        a => ((c * 255 + a / 2) / a).min(255) as u8,
    }
}

/// Premultiplied BGRA (CEF `on_paint`, `stride` bytes per row, `width*4 ≤ stride`) → the
/// planes for `layout` and `fill_type` (M2-D1). The one conversion per slot.
///
/// The un-premultiplying rows split over two threads when the frame is at least
/// [`SPLIT_PIXELS`]; the copy-only rows (Shaped) never split.
pub fn convert(
    src: &[u8],
    width: u32,
    height: u32,
    stride: u32,
    layout: Layout,
    fill_type: FillType,
) -> Converted {
    let split = width as usize * height as usize >= SPLIT_PIXELS;
    convert_with(src, width, height, stride, layout, fill_type, split)
}

/// [`convert`] with the two-thread split chosen by the caller (the bench compares both).
#[allow(clippy::too_many_arguments)]
pub fn convert_with(
    src: &[u8],
    width: u32,
    height: u32,
    stride: u32,
    layout: Layout,
    fill_type: FillType,
    split: bool,
) -> Converted {
    let (w, h, stride) = (width as usize, height as usize, stride as usize);
    assert!(stride >= w * 4, "stride {stride} < width*4 {}", w * 4);
    assert!(
        src.len() >= h.saturating_sub(1) * stride + w * 4 || h == 0,
        "source too short for {w}x{h} at stride {stride}"
    );
    let mut fill = vec![0u8; w * h * 4];
    let mut key = match layout {
        Layout::FillKey => Some(vec![0u8; w * h]),
        Layout::FillAlpha => None,
    };
    let opaque_x = layout == Layout::FillKey;
    let unpremul = fill_type == FillType::Unshaped;
    let lut = unpremultiply_lut();

    let row = |y: usize, out: &mut [u8], kout: Option<&mut [u8]>| {
        let srow = &src[y * stride..y * stride + w * 4];
        if let Some(k) = kout {
            for (x, p) in srow.as_chunks::<4>().0.iter().enumerate() {
                k[x] = p[3];
            }
        }
        if unpremul {
            for (o, p) in out
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(srow.as_chunks::<4>().0)
            {
                let a = p[3];
                if a == 255 {
                    o[..3].copy_from_slice(&p[..3]);
                } else {
                    let t = &lut[a as usize];
                    o[0] = t[p[0] as usize];
                    o[1] = t[p[1] as usize];
                    o[2] = t[p[2] as usize];
                }
                o[3] = if opaque_x { 255 } else { a };
            }
        } else {
            out.copy_from_slice(srow);
            if opaque_x {
                for o in out.as_chunks_mut::<4>().0 {
                    o[3] = 255;
                }
            }
        }
    };

    if split && unpremul && h >= 2 {
        let mid = h / 2;
        let (top, bottom) = fill.split_at_mut(mid * w * 4);
        let (ktop, kbottom) = match key.as_mut() {
            Some(k) => {
                let (a, b) = k.split_at_mut(mid * w);
                (Some(a), Some(b))
            }
            None => (None, None),
        };
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut kb = kbottom;
                for y in mid..h {
                    let o = &mut bottom[(y - mid) * w * 4..(y - mid + 1) * w * 4];
                    let k = kb
                        .as_deref_mut()
                        .map(|k| &mut k[(y - mid) * w..(y - mid + 1) * w]);
                    row(y, o, k);
                }
            });
            let mut kt = ktop;
            for y in 0..mid {
                let o = &mut top[y * w * 4..(y + 1) * w * 4];
                let k = kt.as_deref_mut().map(|k| &mut k[y * w..(y + 1) * w]);
                row(y, o, k);
            }
        });
    } else {
        for y in 0..h {
            let o = &mut fill[y * w * 4..(y + 1) * w * 4];
            let k = key.as_deref_mut().map(|k| &mut k[y * w..(y + 1) * w]);
            row(y, o, k);
        }
    }
    Converted { fill, key }
}

/// KEY on the wire (M2-D1): the 1-bpp key expanded to BGRX with `R = G = B = A`, `X = 255`,
/// into `out` (`key.len() * 4` bytes). The KEY sender thread does this as its copy into the
/// owned NDI frame.
pub fn expand_key(key: &[u8], out: &mut [u8]) {
    assert_eq!(
        out.len(),
        key.len() * 4,
        "KEY expansion needs 4 bytes per pixel"
    );
    for (o, &a) in out.as_chunks_mut::<4>().0.iter_mut().zip(key) {
        o[0] = a;
        o[1] = a;
        o[2] = a;
        o[3] = 255;
    }
}

/// Re-premultiply straight BGRA (`c·a/255`, round half up): the receiver-side oracle's
/// round-trip check (`premul → straight → re-premul` within 1 LSB for `a ≥ 16`, PLAN §7 M2
/// task 7).
pub fn premultiply(c: u8, a: u8) -> u8 {
    ((u32::from(c) * u32::from(a) + 127) / 255) as u8
}

/// Rebuild row `to` from a frame already converted as row `from`, without the source paint.
/// The output process uses it for a *held* paint when the sender set changes (M2-D2) and the
/// ring slot is long gone. Exact for valid premultiplied input: Shaped carries the source RGB,
/// so Shaped → Unshaped is the LUT itself, and Unshaped → Shaped is [`premultiply`], whose
/// round trip is exact (see the tests).
pub fn derive(c: &Converted, from: (Layout, FillType), to: (Layout, FillType)) -> Converted {
    if from == to {
        return c.clone();
    }
    let n = c.fill.len() / 4;
    let alpha = |i: usize| match (&c.key, from.0) {
        (Some(k), Layout::FillKey) => k[i],
        _ => c.fill[i * 4 + 3],
    };
    let lut = unpremultiply_lut();
    let mut fill = Vec::with_capacity(c.fill.len());
    for (i, p) in c.fill.as_chunks::<4>().0.iter().enumerate() {
        let a = alpha(i);
        for &col in &p[..3] {
            fill.push(match (from.1, to.1) {
                (FillType::Shaped, FillType::Unshaped) => lut[a as usize][col as usize],
                (FillType::Unshaped, FillType::Shaped) => premultiply(col, a),
                _ => col,
            });
        }
        fill.push(match to.0 {
            Layout::FillKey => 255,
            Layout::FillAlpha => a,
        });
    }
    let key = match to.0 {
        Layout::FillKey => Some((0..n).map(alpha).collect()),
        Layout::FillAlpha => None,
    };
    Converted { fill, key }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut_matches_the_reference_for_every_pair() {
        let lut = unpremultiply_lut();
        for a in 0..=255u8 {
            for c in 0..=255u8 {
                assert_eq!(
                    lut[a as usize][c as usize],
                    unpremultiply_ref(c, a),
                    "a={a} c={c}"
                );
            }
        }
        // Spot values from the formula: round half up, clamp.
        assert_eq!(lut[0][200], 0);
        assert_eq!(lut[255][77], 77);
        assert_eq!(lut[128][128], 255);
        assert_eq!(lut[128][64], 128); // 64·255/128 = 127.5 → 128
        assert_eq!(lut[3][1], 85);
        assert_eq!(lut[1][2], 255); // out-of-range premultiplied input clamps
    }

    #[test]
    fn lut_is_64_kib() {
        assert_eq!(std::mem::size_of::<[[u8; 256]; 256]>(), 65_536);
    }

    /// `c ≤ a` is valid premultiplied input; un-premultiplying and re-premultiplying it lands
    /// within 1 LSB for `a ≥ 16` (PLAN §7 M2 task 7's oracle criterion).
    #[test]
    fn round_trip_within_one_lsb_for_a_at_least_16() {
        let lut = unpremultiply_lut();
        let worst = |lo: u8| {
            let mut worst = 0i32;
            for a in lo..=255u8 {
                for c in 0..=a {
                    let straight = lut[a as usize][c as usize];
                    let back = premultiply(straight, a);
                    let d = (i32::from(back) - i32::from(c)).abs();
                    worst = worst.max(d);
                    assert!(lo < 16 || d <= 1, "a={a} c={c}: {c} → {straight} → {back}");
                }
            }
            worst
        };
        // With round-half-up both ways the trip is exact (worst 0) for every valid pair, so
        // the 1 LSB bound holds with room; a truncating LUT (`c·255/a`) would miss it.
        assert_eq!(worst(16), 0);
        assert_eq!(worst(1), 0);
        let truncating = |c: u8, a: u8| (u32::from(c) * 255 / u32::from(a)) as u8;
        let lossy = (16..=255u8)
            .flat_map(|a| (0..=a).map(move |c| (c, a)))
            .filter(|&(c, a)| premultiply(truncating(c, a), a) != c)
            .count();
        assert!(lossy > 0, "the check would catch a truncating LUT");
    }

    /// Three pixels: opaque red, half-transparent white, fully transparent (a = 0) with
    /// stray premultiplied bytes that must be zeroed or passed through per fill type.
    fn sample() -> Vec<u8> {
        vec![0, 0, 255, 255, 128, 128, 128, 128, 9, 9, 9, 0]
    }

    #[test]
    fn fill_alpha_unshaped() {
        let c = convert(&sample(), 3, 1, 12, Layout::FillAlpha, FillType::Unshaped);
        assert_eq!(c.key, None);
        assert_eq!(&c.fill[0..4], &[0, 0, 255, 255]);
        assert_eq!(&c.fill[4..8], &[255, 255, 255, 128]);
        assert_eq!(&c.fill[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn fill_alpha_shaped_is_the_paint_unchanged() {
        let s = sample();
        let c = convert(&s, 3, 1, 12, Layout::FillAlpha, FillType::Shaped);
        assert_eq!(c.key, None);
        assert_eq!(c.fill, s);
    }

    #[test]
    fn fill_key_shaped_keeps_rgb_forces_x_and_extracts_key() {
        let c = convert(&sample(), 3, 1, 12, Layout::FillKey, FillType::Shaped);
        assert_eq!(c.key, Some(vec![255, 128, 0]));
        assert_eq!(&c.fill[0..4], &[0, 0, 255, 255]);
        assert_eq!(&c.fill[4..8], &[128, 128, 128, 255]);
        // Shaped uses P.rgb as is (valid input has rgb = 0 at a = 0; M2-D1).
        assert_eq!(&c.fill[8..12], &[9, 9, 9, 255]);
    }

    #[test]
    fn fill_key_unshaped_is_m1s_dump_path() {
        let c = convert(&sample(), 3, 1, 12, Layout::FillKey, FillType::Unshaped);
        assert_eq!(c.key, Some(vec![255, 128, 0]));
        assert_eq!(&c.fill[0..4], &[0, 0, 255, 255]);
        assert_eq!(&c.fill[4..8], &[255, 255, 255, 255]);
        assert_eq!(&c.fill[8..12], &[0, 0, 0, 255]);
    }

    #[test]
    fn stride_padding_is_skipped() {
        // 2 px wide, stride 12 (one padding pixel of garbage per row), 2 rows.
        let src = vec![
            10, 20, 30, 255, 40, 50, 60, 255, 99, 99, 99, 99, //
            1, 2, 3, 255, 4, 5, 6, 255, 77, 77, 77, 77,
        ];
        for (layout, ft) in [
            (Layout::FillAlpha, FillType::Unshaped),
            (Layout::FillAlpha, FillType::Shaped),
            (Layout::FillKey, FillType::Shaped),
            (Layout::FillKey, FillType::Unshaped),
        ] {
            let c = convert(&src, 2, 2, 12, layout, ft);
            assert_eq!(c.fill.len(), 16, "{layout:?} {ft:?}");
            assert_eq!(&c.fill[0..3], &[10, 20, 30]);
            assert_eq!(&c.fill[4..7], &[40, 50, 60]);
            assert_eq!(&c.fill[8..11], &[1, 2, 3]);
            assert_eq!(&c.fill[12..15], &[4, 5, 6]);
            if let Some(k) = &c.key {
                assert_eq!(k, &[255, 255, 255, 255]);
            }
        }
    }

    /// A pseudo-random frame at a size that takes the two-thread split, checked pixel by
    /// pixel against the single-threaded reference for every row.
    #[test]
    fn split_conversion_equals_the_single_threaded_one() {
        let (w, h) = (1280u32, 720u32);
        let mut x = 0x9E37_79B9u32;
        let mut src = vec![0u8; (w * h * 4) as usize];
        for px in src.as_chunks_mut::<4>().0 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let a = (x >> 24) as u8;
            // Valid premultiplied: c ≤ a.
            px[0] = ((x & 0xff) as u8).min(a);
            px[1] = (((x >> 8) & 0xff) as u8).min(a);
            px[2] = (((x >> 16) & 0xff) as u8).min(a);
            px[3] = a;
        }
        for (layout, ft) in [
            (Layout::FillAlpha, FillType::Unshaped),
            (Layout::FillAlpha, FillType::Shaped),
            (Layout::FillKey, FillType::Shaped),
            (Layout::FillKey, FillType::Unshaped),
        ] {
            let got = convert_with(&src, w, h, w * 4, layout, ft, true);
            assert_eq!(
                got,
                convert_with(&src, w, h, w * 4, layout, ft, false),
                "{layout:?} {ft:?}: split and single-threaded differ"
            );
            // Reference: per pixel from the formula.
            let mut fill = Vec::with_capacity(src.len());
            for p in src.as_chunks::<4>().0 {
                let a = p[3];
                for &c in &p[..3] {
                    fill.push(if ft == FillType::Unshaped {
                        unpremultiply_ref(c, a)
                    } else {
                        c
                    });
                }
                fill.push(if layout == Layout::FillKey { 255 } else { a });
            }
            assert!(got.fill == fill, "{layout:?} {ft:?}: fill differs");
            match layout {
                Layout::FillKey => {
                    let key: Vec<u8> = src.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
                    assert_eq!(got.key.as_deref(), Some(key.as_slice()));
                }
                Layout::FillAlpha => assert_eq!(got.key, None),
            }
        }
    }

    /// Every row derived from every other row equals that row converted from the source.
    #[test]
    fn derived_rows_equal_converted_rows() {
        let (w, h) = (64u32, 8u32);
        let mut x = 0x1234_5678u32;
        let mut src = vec![0u8; (w * h * 4) as usize];
        for px in src.as_chunks_mut::<4>().0 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let a = (x >> 24) as u8;
            px[0] = ((x & 0xff) as u8).min(a);
            px[1] = (((x >> 8) & 0xff) as u8).min(a);
            px[2] = (((x >> 16) & 0xff) as u8).min(a);
            px[3] = a;
        }
        let rows = [
            (Layout::FillAlpha, FillType::Unshaped),
            (Layout::FillAlpha, FillType::Shaped),
            (Layout::FillKey, FillType::Shaped),
            (Layout::FillKey, FillType::Unshaped),
        ];
        for from in rows {
            let have = convert(&src, w, h, w * 4, from.0, from.1);
            for to in rows {
                let want = convert(&src, w, h, w * 4, to.0, to.1);
                assert!(derive(&have, from, to) == want, "{from:?} → {to:?}");
            }
        }
    }

    #[test]
    fn key_expands_to_bgrx_grey() {
        let key = [0u8, 128, 255];
        let mut out = [0u8; 12];
        expand_key(&key, &mut out);
        assert_eq!(out, [0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn zero_sized_frames_are_fine() {
        let c = convert(&[], 0, 0, 0, Layout::FillKey, FillType::Unshaped);
        assert!(c.fill.is_empty());
        assert_eq!(c.key, Some(Vec::new()));
    }
}
