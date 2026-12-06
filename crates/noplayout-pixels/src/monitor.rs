//! The program monitor helper (M2-D6, E-013, E-030): composite premultiplied BGRA over a
//! checkerboard (16 px squares, `#666` / `#999`), downscale to the monitor size, JPEG.
//!
//! Pure Rust and permissively licensed: `fast_image_resize` (MIT OR Apache-2.0) and
//! `jpeg-encoder` ((MIT OR Apache-2.0) AND IJG; the IJG notice is in `NOTICE`). ADR 0080.

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use jpeg_encoder::{ColorType, Encoder};

/// Checkerboard square size in source pixels (UI.md §2.2: 16 px).
pub const CHECKER_PX: u32 = 16;
/// The two checkerboard greys (`#666`, `#999`).
pub const CHECKER_DARK: u8 = 0x66;
pub const CHECKER_LIGHT: u8 = 0x99;

/// Reusable buffers for one monitor stream (the resizer keeps its own scratch).
pub struct Monitor {
    width: u32,
    height: u32,
    quality: u8,
    resizer: Resizer,
    composite: Vec<u8>,
    small: Image<'static>,
    jpeg: Vec<u8>,
}

/// Why a monitor frame could not be made. (`thiserror` is left out on purpose: this crate's
/// tree stays at the two image crates.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorError {
    Resize(String),
    Jpeg(String),
    /// The monitor size does not fit a JPEG header (max 65535 a side).
    TooLarge {
        w: u32,
        h: u32,
    },
}

impl std::fmt::Display for MonitorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MonitorError::Resize(e) => write!(f, "monitor resize: {e}"),
            MonitorError::Jpeg(e) => write!(f, "monitor JPEG: {e}"),
            MonitorError::TooLarge { w, h } => {
                write!(
                    f,
                    "monitor frame of {w}x{h} does not fit a JPEG (max 65535)"
                )
            }
        }
    }
}

impl std::error::Error for MonitorError {}

impl Monitor {
    /// A monitor producing `width`×`height` JPEGs at `quality` (1–100).
    pub fn new(width: u32, height: u32, quality: u8) -> Self {
        Monitor {
            width,
            height,
            quality: quality.clamp(1, 100),
            resizer: Resizer::new(),
            composite: Vec::new(),
            small: Image::new(width, height, PixelType::U8x4),
            jpeg: Vec::new(),
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// One monitor frame from premultiplied BGRA (`width*height*4` bytes, tightly packed):
    /// checkerboard composite, downscale, JPEG q`quality`. Returns the JPEG bytes (SOI … EOI).
    pub fn encode(&mut self, bgra: &[u8], width: u32, height: u32) -> Result<&[u8], MonitorError> {
        self.encode_planes(
            &Planes {
                fill: bgra,
                key: None,
                premultiplied: true,
            },
            width,
            height,
        )
    }

    /// One monitor frame from premultiplied BGRA that is already composited (the preview
    /// browser paints the cue slot over the page's black background, D-007 / ADR 0124): no
    /// checkerboard, the alpha byte is ignored, downscale and JPEG only. The cheapest path for
    /// the standby renderer's non-real-time preview-monitor thread.
    pub fn encode_opaque(
        &mut self,
        bgra: &[u8],
        width: u32,
        height: u32,
    ) -> Result<&[u8], MonitorError> {
        let src = ImageRef::new(width, height, bgra, PixelType::U8x4)
            .map_err(|e| MonitorError::Resize(e.to_string()))?;
        self.resize_and_encode(&src)
    }

    /// One monitor frame from a converted slot (any M2-D1 row): the fill plane with its alpha
    /// in the 4th byte or in a separate 1-bpp key, straight or premultiplied.
    pub fn encode_planes(
        &mut self,
        planes: &Planes<'_>,
        width: u32,
        height: u32,
    ) -> Result<&[u8], MonitorError> {
        composite(planes, width, height, &mut self.composite);
        let src = ImageRef::new(width, height, &self.composite, PixelType::U8x4)
            .map_err(|e| MonitorError::Resize(e.to_string()))?;
        // The borrow of `self.composite` ends inside this call, so split the method.
        let small = &mut self.small;
        let resizer = &mut self.resizer;
        let (w, h) = (self.width, self.height);
        if small.width() != w || small.height() != h {
            *small = Image::new(w, h, PixelType::U8x4);
        }
        let opts = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
            .use_alpha(false);
        resizer
            .resize(&src, small, &opts)
            .map_err(|e| MonitorError::Resize(e.to_string()))?;
        self.encode_small()
    }

    /// Downscale `src` (opaque 4 bpp) into the monitor size and JPEG it.
    fn resize_and_encode(&mut self, src: &ImageRef<'_>) -> Result<&[u8], MonitorError> {
        if self.small.width() != self.width || self.small.height() != self.height {
            self.small = Image::new(self.width, self.height, PixelType::U8x4);
        }
        // The composite is opaque, so alpha needs no multiply/divide. Bilinear is plenty for
        // a 4:1 monitor and about half the cost of Lanczos3.
        let opts = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::Bilinear))
            .use_alpha(false);
        self.resizer
            .resize(src, &mut self.small, &opts)
            .map_err(|e| MonitorError::Resize(e.to_string()))?;
        self.encode_small()
    }

    /// JPEG the downscaled frame in `self.small`.
    fn encode_small(&mut self) -> Result<&[u8], MonitorError> {
        let (w, h) = (u16::try_from(self.width), u16::try_from(self.height));
        let (Ok(w), Ok(h)) = (w, h) else {
            return Err(MonitorError::TooLarge {
                w: self.width,
                h: self.height,
            });
        };
        self.jpeg.clear();
        let enc = Encoder::new(&mut self.jpeg, self.quality);
        enc.encode(self.small.buffer(), w, h, ColorType::Bgra)
            .map_err(|e| MonitorError::Jpeg(e.to_string()))?;
        Ok(&self.jpeg)
    }
}

/// A converted slot as the monitor sees it: `fill` is BGRA/BGRX (4 bpp, packed); the alpha is
/// `key` (1 bpp) when present, else `fill`'s 4th byte; `premultiplied` says whether `fill`'s
/// colour is already multiplied by that alpha (Shaped) or straight (Unshaped).
#[derive(Debug, Clone, Copy)]
pub struct Planes<'a> {
    pub fill: &'a [u8],
    pub key: Option<&'a [u8]>,
    pub premultiplied: bool,
}

/// `out` = premultiplied `bgra` over the checkerboard, opaque BGRX (alpha byte 255).
/// `over = src + bg·(255 − a)/255`.
pub fn composite_checkerboard(bgra: &[u8], width: u32, height: u32, out: &mut Vec<u8>) {
    composite(
        &Planes {
            fill: bgra,
            key: None,
            premultiplied: true,
        },
        width,
        height,
        out,
    );
}

/// `out` = `planes` over the checkerboard, opaque BGRX. Premultiplied:
/// `src + bg·(255 − a)/255`; straight: `(src·a + bg·(255 − a))/255`.
pub fn composite(planes: &Planes<'_>, width: u32, height: u32, out: &mut Vec<u8>) {
    let (w, h) = (width as usize, height as usize);
    out.clear();
    out.resize(w * h * 4, 0);
    for y in 0..h {
        let cy = (y / CHECKER_PX as usize) & 1;
        let srow = &planes.fill[y * w * 4..(y + 1) * w * 4];
        let krow = planes.key.map(|k| &k[y * w..(y + 1) * w]);
        let orow = &mut out[y * w * 4..(y + 1) * w * 4];
        for (x, (o, p)) in orow
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(srow.as_chunks::<4>().0)
            .enumerate()
        {
            let cx = (x / CHECKER_PX as usize) & 1;
            let bg = u32::from(if cx == cy {
                CHECKER_LIGHT
            } else {
                CHECKER_DARK
            });
            let a = u32::from(krow.map_or(p[3], |k| k[x]));
            let inv = 255 - a;
            if planes.premultiplied {
                let bgc = ((bg * inv + 127) / 255) as u8;
                o[0] = p[0].saturating_add(bgc);
                o[1] = p[1].saturating_add(bgc);
                o[2] = p[2].saturating_add(bgc);
            } else {
                for c in 0..3 {
                    o[c] = ((u32::from(p[c]) * a + bg * inv + 127) / 255) as u8;
                }
            }
            o[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkerboard_shows_where_alpha_is_zero() {
        let (w, h) = (64u32, 32u32);
        let src = vec![0u8; (w * h * 4) as usize];
        let mut out = Vec::new();
        composite_checkerboard(&src, w, h, &mut out);
        assert_eq!(out.len(), src.len());
        let px = |x: usize, y: usize| &out[(y * w as usize + x) * 4..(y * w as usize + x) * 4 + 4];
        assert_eq!(px(0, 0), &[0x99, 0x99, 0x99, 255]);
        assert_eq!(px(16, 0), &[0x66, 0x66, 0x66, 255]);
        assert_eq!(px(0, 16), &[0x66, 0x66, 0x66, 255]);
        assert_eq!(px(16, 16), &[0x99, 0x99, 0x99, 255]);
        assert_eq!(px(15, 15), &[0x99, 0x99, 0x99, 255]);
    }

    #[test]
    fn opaque_pixels_cover_the_checkerboard_and_half_alpha_blends() {
        let mut src = vec![0u8; 2 * 4];
        src[..4].copy_from_slice(&[10, 20, 30, 255]);
        src[4..].copy_from_slice(&[0, 0, 128, 128]); // premultiplied half red
        let mut out = Vec::new();
        composite_checkerboard(&src, 2, 1, &mut out);
        assert_eq!(&out[..4], &[10, 20, 30, 255]);
        // bg #999 at 127/255: 0x99·127/255 = 76 (round)
        let bg = ((0x99u32 * 127 + 127) / 255) as u8;
        assert_eq!(&out[4..8], &[bg, bg, 128 + bg, 255]);
    }

    /// Straight fill + separate key (FillKey rows) and premultiplied fill composite to the same
    /// picture as the premultiplied BGRA of the same pixel.
    #[test]
    fn straight_and_key_planes_match_the_premultiplied_composite() {
        // Premultiplied half-alpha pure red over the light square.
        let premul = [0u8, 0, 128, 128];
        let straight_fill = [0u8, 0, 255, 255]; // BGRX, straight red
        let key = [128u8];
        let mut want = Vec::new();
        composite_checkerboard(&premul, 1, 1, &mut want);
        let mut got = Vec::new();
        composite(
            &Planes {
                fill: &straight_fill,
                key: Some(&key),
                premultiplied: false,
            },
            1,
            1,
            &mut got,
        );
        for c in 0..3 {
            assert!(
                (i32::from(got[c]) - i32::from(want[c])).abs() <= 1,
                "{got:?} vs {want:?}"
            );
        }
        // Shaped fill + key: the same bytes as the premultiplied BGRA path.
        let shaped_fill = [0u8, 0, 128, 255];
        composite(
            &Planes {
                fill: &shaped_fill,
                key: Some(&key),
                premultiplied: true,
            },
            1,
            1,
            &mut got,
        );
        assert_eq!(got, want);
    }

    #[test]
    fn encodes_a_jpeg_of_the_monitor_size() {
        let (w, h) = (1920u32, 1080u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        // An opaque block in the middle.
        for y in 400..680usize {
            for x in 800..1120usize {
                let i = (y * w as usize + x) * 4;
                src[i..i + 4].copy_from_slice(&[200, 50, 20, 255]);
            }
        }
        let mut m = Monitor::new(480, 270, 80);
        let jpeg = m.encode(&src, w, h).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "SOI");
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9], "EOI");
        // SOF0 (baseline) carries height then width, big-endian, after the 0xFFC0 marker.
        let sof = jpeg
            .windows(2)
            .position(|p| p == [0xFF, 0xC0])
            .expect("baseline SOF0");
        let hgt = u16::from_be_bytes([jpeg[sof + 5], jpeg[sof + 6]]);
        let wid = u16::from_be_bytes([jpeg[sof + 7], jpeg[sof + 8]]);
        assert_eq!((wid, hgt), (480, 270));
        assert!(
            jpeg.len() > 1000 && jpeg.len() < 200_000,
            "{} bytes",
            jpeg.len()
        );
        // A second frame reuses the buffers and gives the same bytes.
        let first = jpeg.to_vec();
        assert_eq!(m.encode(&src, w, h).unwrap(), first.as_slice());
    }

    /// ADR 0124: the preview path has no checkerboard. A transparent (all-zero) source encodes
    /// as black, not grey squares, and an opaque block lands where the program path puts it.
    #[test]
    fn opaque_encode_skips_the_checkerboard_and_keeps_the_monitor_size() {
        let (w, h) = (1920u32, 1080u32);
        let mut m = Monitor::new(480, 270, 80);
        let clear = vec![0u8; (w * h * 4) as usize];
        let black = m.encode_opaque(&clear, w, h).unwrap().to_vec();
        assert_eq!(&black[..2], &[0xFF, 0xD8]);
        assert_eq!(&black[black.len() - 2..], &[0xFF, 0xD9]);
        let sof = black.windows(2).position(|p| p == [0xFF, 0xC0]).unwrap();
        let hgt = u16::from_be_bytes([black[sof + 5], black[sof + 6]]);
        let wid = u16::from_be_bytes([black[sof + 7], black[sof + 8]]);
        assert_eq!((wid, hgt), (480, 270));
        // The same transparent source through the program path is a checkerboard: a visibly
        // larger JPEG than a flat black frame.
        let checker = m.encode(&clear, w, h).unwrap().to_vec();
        assert!(
            checker.len() > black.len() * 2,
            "checkerboard {} bytes vs black {} bytes",
            checker.len(),
            black.len()
        );
        // An opaque block encodes identically whether or not the alpha byte is set: the
        // preview ignores alpha (the page is over black already).
        let mut src = clear.clone();
        for y in 400..680usize {
            for x in 800..1120usize {
                let i = (y * w as usize + x) * 4;
                src[i..i + 4].copy_from_slice(&[200, 50, 20, 255]);
            }
        }
        let with_alpha = m.encode_opaque(&src, w, h).unwrap().to_vec();
        for px in src.as_chunks_mut::<4>().0 {
            px[3] = 0;
        }
        assert_eq!(m.encode_opaque(&src, w, h).unwrap(), with_alpha.as_slice());
        // Alternating paths share the buffers without disturbing each other.
        assert_eq!(m.encode(&clear, w, h).unwrap(), checker.as_slice());
        assert_eq!(m.encode_opaque(&clear, w, h).unwrap(), black.as_slice());
    }

    #[test]
    fn bad_quality_is_clamped_and_small_frames_work() {
        let mut m = Monitor::new(8, 4, 0);
        assert_eq!(m.quality, 1);
        let src = vec![0u8; 32 * 16 * 4];
        let jpeg = m.encode(&src, 32, 16).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
    }
}
