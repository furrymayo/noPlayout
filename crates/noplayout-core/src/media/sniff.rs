//! Type from magic bytes and dimensions from the header, without decoding (ADR 0177 §4.5).
//! `Content-Type` is never consulted. Every reader here is bounds-checked and reads a few
//! dozen bytes (AVIF walks its box tree, which is small too).

use super::MediaType;

/// Bytes of prolog the SVG sniff tolerates before it gives up (whitespace, declaration,
/// comments, a DOCTYPE the parser then rejects).
pub const UNDECIDED_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sniff {
    /// A raster type (PNG, JPEG, GIF, WebP, AVIF).
    Image(MediaType),
    /// The document starts with an `svg` element after the optional BOM, XML declaration,
    /// comments and whitespace; the parser decides whether it is acceptable.
    Svg,
    /// Not enough bytes yet to decide (an SVG prolog in progress, or fewer than 12 bytes).
    Undecided,
    NotAnImage,
}

/// Sniff the first bytes of a body. Called on a growing prefix while the stream arrives.
pub fn sniff(prefix: &[u8]) -> Sniff {
    if prefix.len() < 12 {
        // Every raster signature is decided within 12 bytes; an SVG prolog may need more.
        return match svg_prefix(prefix) {
            SvgPrefix::No => {
                if prefix.len() >= 8 {
                    raster(prefix).map_or(Sniff::NotAnImage, Sniff::Image)
                } else {
                    Sniff::Undecided
                }
            }
            SvgPrefix::NeedMore => Sniff::Undecided,
            SvgPrefix::Yes => Sniff::Svg,
        };
    }
    if let Some(kind) = raster(prefix) {
        return Sniff::Image(kind);
    }
    match svg_prefix(prefix) {
        SvgPrefix::Yes => Sniff::Svg,
        SvgPrefix::NeedMore if prefix.len() <= UNDECIDED_LIMIT => Sniff::Undecided,
        _ => Sniff::NotAnImage,
    }
}

fn raster(b: &[u8]) -> Option<MediaType> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(MediaType::Png);
    }
    if b.starts_with(b"\xff\xd8\xff") {
        return Some(MediaType::Jpeg);
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some(MediaType::Gif);
    }
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some(MediaType::Webp);
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" && is_avif_brand_list(b) {
        return Some(MediaType::Avif);
    }
    None
}

/// `ftyp` major brand or any compatible brand `avif` / `avis`.
fn is_avif_brand_list(b: &[u8]) -> bool {
    let size = be_u32(b, 0).unwrap_or(0) as usize;
    let end = size.clamp(12, b.len()).min(b.len());
    let mut i = 8;
    while i + 4 <= end {
        if matches!(&b[i..i + 4], b"avif" | b"avis") {
            return true;
        }
        i += 4;
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvgPrefix {
    Yes,
    No,
    NeedMore,
}

/// Does the document start with an `svg` element after an optional UTF-8 BOM, whitespace, an
/// XML declaration, comments, processing instructions and (for the parser to reject) a DOCTYPE?
pub fn svg_prefix(b: &[u8]) -> SvgPrefix {
    let mut i = 0;
    if b.starts_with(b"\xef\xbb\xbf") {
        i = 3;
    }
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return SvgPrefix::NeedMore;
        }
        if b[i] != b'<' {
            return SvgPrefix::No;
        }
        let rest = &b[i..];
        if rest.len() < 2 {
            return SvgPrefix::NeedMore;
        }
        if rest.starts_with(b"<?") {
            match find(rest, b"?>") {
                Some(end) => i += end + 2,
                None => return SvgPrefix::NeedMore,
            }
            continue;
        }
        if rest.starts_with(b"<!--") {
            match find(&rest[4..], b"-->") {
                Some(end) => i += 4 + end + 3,
                None => return SvgPrefix::NeedMore,
            }
            continue;
        }
        if rest.len() >= 9 && rest[..9].eq_ignore_ascii_case(b"<!DOCTYPE") {
            match doctype_end(rest) {
                Some(end) => i += end,
                None => return SvgPrefix::NeedMore,
            }
            continue;
        }
        if rest.starts_with(b"<!") {
            return SvgPrefix::No;
        }
        // An element: read its name (letters, digits, `:`, `-`, `_`, `.`) and compare the
        // local part (after a namespace prefix) with `svg`.
        let mut j = 1;
        while j < rest.len()
            && (rest[j].is_ascii_alphanumeric() || matches!(rest[j], b':' | b'-' | b'_' | b'.'))
        {
            j += 1;
        }
        if j >= rest.len() {
            return SvgPrefix::NeedMore;
        }
        if !(rest[j].is_ascii_whitespace() || matches!(rest[j], b'>' | b'/')) {
            return SvgPrefix::No;
        }
        let name = &rest[1..j];
        let local = name
            .iter()
            .rposition(|c| *c == b':')
            .map_or(name, |p| &name[p + 1..]);
        return if local == b"svg" {
            SvgPrefix::Yes
        } else {
            SvgPrefix::No
        };
    }
}

/// The byte offset just past a DOCTYPE's closing `>`, skipping an internal subset `[...]` and
/// quoted strings. `None` while incomplete.
fn doctype_end(b: &[u8]) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    for (i, c) in b.iter().enumerate().skip(9) {
        match quote {
            Some(q) => {
                if *c == q {
                    quote = None;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(*c),
                b'[' => depth += 1,
                b']' => depth = depth.saturating_sub(1),
                b'>' if depth == 0 => return Some(i + 1),
                _ => {}
            },
        }
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn be_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]))
}
fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]))
}
fn be_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *b.get(at)?,
        *b.get(at + 1)?,
        *b.get(at + 2)?,
        *b.get(at + 3)?,
    ]))
}
fn le_u24(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *b.get(at)?,
        *b.get(at + 1)?,
        *b.get(at + 2)?,
        0,
    ]))
}

/// `(width, height)` from a raster header. `None` when the header is malformed or truncated,
/// which the fetcher reports as "not an image".
pub fn dimensions(kind: MediaType, b: &[u8]) -> Option<(u32, u32)> {
    let dims = match kind {
        MediaType::Png => {
            if b.get(12..16)? != b"IHDR" {
                return None;
            }
            (be_u32(b, 16)?, be_u32(b, 20)?)
        }
        MediaType::Gif => (u32::from(le_u16(b, 6)?), u32::from(le_u16(b, 8)?)),
        MediaType::Jpeg => jpeg_dimensions(b)?,
        MediaType::Webp => webp_dimensions(b)?,
        MediaType::Avif => avif_dimensions(b)?,
        MediaType::Svg => return None,
    };
    (dims.0 > 0 && dims.1 > 0).then_some(dims)
}

fn jpeg_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    loop {
        while *b.get(i)? != 0xff {
            i += 1;
        }
        while *b.get(i)? == 0xff {
            i += 1;
        }
        let marker = *b.get(i)?;
        i += 1;
        match marker {
            // Start-of-frame markers (every SOFn except DHT C4, JPG C8, DAC CC).
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                let height = u32::from(be_u16(b, i + 3)?);
                let width = u32::from(be_u16(b, i + 5)?);
                return Some((width, height));
            }
            // Stand-alone markers without a length.
            0xd0..=0xd9 | 0x01 => {}
            0xda => return None, // Start of scan before any frame header.
            _ => {
                let len = usize::from(be_u16(b, i)?);
                i += len;
            }
        }
    }
}

fn webp_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8 " => {
            if b.get(23..26)? != b"\x9d\x01\x2a" {
                return None;
            }
            Some((
                u32::from(le_u16(b, 26)? & 0x3fff),
                u32::from(le_u16(b, 28)? & 0x3fff),
            ))
        }
        b"VP8L" => {
            if *b.get(20)? != 0x2f {
                return None;
            }
            let bits = u32::from_le_bytes([*b.get(21)?, *b.get(22)?, *b.get(23)?, *b.get(24)?]);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => Some((le_u24(b, 24)? + 1, le_u24(b, 27)? + 1)),
        _ => None,
    }
}

/// ISOBMFF: `meta` (full box) → `iprp` → `ipco` → `ispe` (full box: width, height).
fn avif_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let meta = find_box(b, 0, b.len(), b"meta")?;
    let iprp = find_box(b, meta.0 + 4, meta.1, b"iprp")?;
    let ipco = find_box(b, iprp.0, iprp.1, b"ipco")?;
    let mut from = ipco.0;
    let mut largest: Option<(u32, u32)> = None;
    while let Some(ispe) = find_box(b, from, ipco.1, b"ispe") {
        // Read only this property's payload, not bytes from the following box.
        let payload = b.get(ispe.0..ispe.1)?;
        let size = (be_u32(payload, 4)?, be_u32(payload, 8)?);
        largest = Some(largest.map_or(size, |(w, h)| (w.max(size.0), h.max(size.1))));
        from = ispe.1;
    }
    largest
}

/// The payload range `(start, end)` of the first box named `kind` between `from` and `to`.
fn find_box(b: &[u8], mut from: usize, to: usize, kind: &[u8; 4]) -> Option<(usize, usize)> {
    let to = to.min(b.len());
    while from + 8 <= to {
        let mut size = be_u32(b, from)? as usize;
        let name = b.get(from + 4..from + 8)?;
        let mut header = 8;
        if size == 1 {
            let hi = be_u32(b, from + 8)? as usize;
            let lo = be_u32(b, from + 12)? as usize;
            size = (hi << 32) | lo;
            header = 16;
        } else if size == 0 {
            size = to - from;
        }
        if size < header {
            return None;
        }
        let end = from.checked_add(size)?.min(to);
        if name == kind {
            return Some((from + header, end));
        }
        from = end;
    }
    None
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Header-only image bytes for the tests: nothing here decodes.

    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend_from_slice(&13u32.to_be_bytes());
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&width.to_be_bytes());
        b.extend_from_slice(&height.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0]);
        b.extend_from_slice(&[0, 0, 0, 0]); // crc (unchecked)
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(b"IEND");
        b.extend_from_slice(&[0xae, 0x42, 0x60, 0x82]);
        b
    }
    pub fn gif(width: u16, height: u16) -> Vec<u8> {
        let mut b = b"GIF89a".to_vec();
        b.extend_from_slice(&width.to_le_bytes());
        b.extend_from_slice(&height.to_le_bytes());
        b.extend_from_slice(&[0, 0, 0, 0x3b]);
        b
    }
    pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8];
        // APP0 with a JFIF identifier (length 16).
        b.extend_from_slice(&[0xff, 0xe0, 0x00, 0x10]);
        b.extend_from_slice(b"JFIF\0");
        b.extend_from_slice(&[1, 1, 0, 0, 1, 0, 1, 0, 0]);
        // A DHT segment to skip (length 4, dummy).
        b.extend_from_slice(&[0xff, 0xc4, 0x00, 0x04, 0x00, 0x00]);
        // SOF0.
        b.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
        b.extend_from_slice(&height.to_be_bytes());
        b.extend_from_slice(&width.to_be_bytes());
        b.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        b.extend_from_slice(&[0xff, 0xd9]);
        b
    }
    pub fn webp_vp8x(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"RIFF".to_vec();
        b.extend_from_slice(&30u32.to_le_bytes());
        b.extend_from_slice(b"WEBPVP8X");
        b.extend_from_slice(&10u32.to_le_bytes());
        b.extend_from_slice(&[0x10, 0, 0, 0]);
        let w = (width - 1).to_le_bytes();
        let h = (height - 1).to_le_bytes();
        b.extend_from_slice(&w[..3]);
        b.extend_from_slice(&h[..3]);
        b
    }
    pub fn webp_vp8l(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"RIFF".to_vec();
        b.extend_from_slice(&20u32.to_le_bytes());
        b.extend_from_slice(b"WEBPVP8L");
        b.extend_from_slice(&8u32.to_le_bytes());
        b.push(0x2f);
        let bits = (width - 1) | ((height - 1) << 14);
        b.extend_from_slice(&bits.to_le_bytes());
        b
    }
    fn full_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = ((payload.len() + 12) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend_from_slice(&[0, 0, 0, 0]);
        b.extend_from_slice(payload);
        b
    }
    fn plain_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut b = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend_from_slice(payload);
        b
    }
    pub fn avif(width: u32, height: u32) -> Vec<u8> {
        avif_extents(&[(width, height)])
    }

    pub fn avif_extents(extents: &[(u32, u32)]) -> Vec<u8> {
        let mut ipco_payload = full_box(b"pixi", &[3, 8, 8, 8]);
        for (width, height) in extents {
            let mut ispe = width.to_be_bytes().to_vec();
            ispe.extend_from_slice(&height.to_be_bytes());
            ipco_payload.extend(full_box(b"ispe", &ispe));
        }
        let ipco = plain_box(b"ipco", &ipco_payload);
        let iprp = plain_box(b"iprp", &ipco);
        let hdlr = full_box(b"hdlr", b"\0\0\0\0pict\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let mut meta_payload = hdlr;
        meta_payload.extend(iprp);
        let meta = full_box(b"meta", &meta_payload);
        let mut ftyp = b"avif".to_vec();
        ftyp.extend_from_slice(&0u32.to_be_bytes());
        ftyp.extend_from_slice(b"avifmif1miaf");
        let mut b = plain_box(b"ftyp", &ftyp);
        b.extend(meta);
        b.extend(plain_box(b"mdat", &[0; 8]));
        b
    }
    pub fn svg(width: u32, height: u32, body: &str) -> Vec<u8> {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- logo -->\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">{body}</svg>\n"
        )
        .into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn magic_bytes_decide_every_type_and_refuse_the_rest() {
        assert_eq!(sniff(&png(2, 3)), Sniff::Image(MediaType::Png));
        assert_eq!(sniff(&jpeg(4, 5)), Sniff::Image(MediaType::Jpeg));
        assert_eq!(sniff(&gif(6, 7)), Sniff::Image(MediaType::Gif));
        assert_eq!(sniff(&webp_vp8x(8, 9)), Sniff::Image(MediaType::Webp));
        assert_eq!(sniff(&webp_vp8l(10, 11)), Sniff::Image(MediaType::Webp));
        assert_eq!(sniff(&avif(12, 13)), Sniff::Image(MediaType::Avif));
        assert_eq!(sniff(&svg(1, 1, "")), Sniff::Svg);
        assert_eq!(sniff(b"\xef\xbb\xbf  <svg/>"), Sniff::Svg);
        assert_eq!(sniff(b"<svg:svg xmlns:svg='x'/>"), Sniff::Svg);
        assert_eq!(
            sniff(b"<!DOCTYPE svg [<!ENTITY a \"b>\">]><svg/>"),
            Sniff::Svg
        );
        assert_eq!(sniff(b"<html><body>hi</body></html>"), Sniff::NotAnImage);
        assert_eq!(sniff(b"<!DOCTYPE html><html></html>"), Sniff::NotAnImage);
        assert_eq!(sniff(b"{\"json\": true, \"x\": 1}"), Sniff::NotAnImage);
        assert_eq!(sniff(b"GIF8"), Sniff::Undecided);
        assert_eq!(sniff(b"<?xml version=\"1.0\"?>"), Sniff::Undecided);
        assert_eq!(sniff(b"<!-- a very long comment"), Sniff::Undecided);
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBP"), Sniff::Image(MediaType::Webp));
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVEfmt "), Sniff::NotAnImage);
        let mut long = b"<!-- ".to_vec();
        long.extend(std::iter::repeat_n(b'x', UNDECIDED_LIMIT + 1));
        assert_eq!(sniff(&long), Sniff::NotAnImage);
    }

    #[test]
    fn avif_uses_maximum_width_and_height_across_all_extents() {
        let image = avif_extents(&[(1, 1), (8192, 2), (3, 8192)]);
        assert_eq!(dimensions(MediaType::Avif, &image), Some((8192, 8192)));
        let (w, h) = dimensions(MediaType::Avif, &image).unwrap();
        assert!(u64::from(w) * u64::from(h) > super::super::MAX_PIXELS);
    }

    #[test]
    fn header_dimensions_without_decoding() {
        assert_eq!(dimensions(MediaType::Png, &png(640, 480)), Some((640, 480)));
        assert_eq!(
            dimensions(MediaType::Jpeg, &jpeg(1920, 1080)),
            Some((1920, 1080))
        );
        assert_eq!(dimensions(MediaType::Gif, &gif(16, 9)), Some((16, 9)));
        assert_eq!(
            dimensions(MediaType::Webp, &webp_vp8x(4000, 3000)),
            Some((4000, 3000))
        );
        assert_eq!(
            dimensions(MediaType::Webp, &webp_vp8l(300, 200)),
            Some((300, 200))
        );
        assert_eq!(
            dimensions(MediaType::Avif, &avif(2048, 2048)),
            Some((2048, 2048))
        );
        assert_eq!(
            dimensions(MediaType::Png, &png(65535, 65535)),
            Some((65535, 65535))
        );
        // Truncated or malformed headers are "not an image", never a panic.
        assert_eq!(dimensions(MediaType::Png, &png(1, 1)[..20]), None);
        assert_eq!(dimensions(MediaType::Png, &png(0, 1)), None);
        assert_eq!(dimensions(MediaType::Jpeg, &[0xff, 0xd8, 0xff, 0xda]), None);
        assert_eq!(dimensions(MediaType::Gif, b"GIF89a\x01"), None);
        assert_eq!(dimensions(MediaType::Webp, b"RIFF\0\0\0\0WEBPXXXX"), None);
        assert_eq!(dimensions(MediaType::Avif, &avif(1, 1)[..40]), None);
        assert_eq!(dimensions(MediaType::Svg, &svg(1, 1, "")), None);
    }
}
