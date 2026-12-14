//! SVG is rejected, not sanitised (ADR 0177 §4.5): parse with `quick-xml` and refuse on any
//! DOCTYPE or ENTITY declaration, a `script` or `foreignObject` element, any attribute whose
//! name starts with `on`, an external href or CSS reference, an unchecked nested raster,
//! any `javascript:` value, non-UTF-8 input, unclosed elements, or any parse error. Logos do
//! not need script; one rule we can test beats a sanitiser we cannot.

use quick_xml::Reader;
use quick_xml::events::Event;
use quick_xml::events::attributes::Attribute;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SvgReject {
    /// The root element is not `svg` (the sniff was fooled by a prolog): "not an image".
    NotSvg,
    /// One of the §4.5 rules fired; the reason is for the log, never for the operator.
    Unsafe(&'static str),
}

/// `(width, height)` from the root's `width` / `height` attributes or its `viewBox`, `0` when
/// the document does not say.
pub fn check(bytes: &[u8]) -> Result<(u32, u32), SvgReject> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| SvgReject::Unsafe("not UTF-8"))?;
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(false);
    let mut root: Option<(u32, u32)> = None;
    let mut depth = 0usize;
    let mut style_depth = None;
    let mut css = String::new();
    let mut nested_pixels = 0u64;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| SvgReject::Unsafe("parse error"))?;
        let opening = matches!(&event, Event::Start(_));
        match event {
            Event::DocType(_) => return Err(SvgReject::Unsafe("DOCTYPE")),
            Event::GeneralRef(entity) => {
                if !predefined_entity(&entity) {
                    return Err(SvgReject::Unsafe("entity reference"));
                }
                if style_depth.is_some() {
                    let reference = format!("&{};", &*entity);
                    let value = quick_xml::escape::unescape(&reference)
                        .map_err(|_| SvgReject::Unsafe("CSS entity"))?;
                    css.push_str(&value);
                }
            }
            Event::PI(pi) => {
                if pi.target().eq_ignore_ascii_case("xml-stylesheet") {
                    return Err(SvgReject::Unsafe("stylesheet instruction"));
                }
            }
            Event::Start(start) | Event::Empty(start) => {
                if depth == 0 && root.is_some() {
                    return Err(SvgReject::Unsafe("multiple root elements"));
                }
                if opening {
                    depth += 1;
                }
                let local = start.local_name();
                let local: &str = local.as_ref();
                if local.eq_ignore_ascii_case("style") && opening && style_depth.is_none() {
                    // Keep collecting through nested elements until the outer style ends.
                    style_depth = Some(depth);
                }
                if local.eq_ignore_ascii_case("script")
                    || local.eq_ignore_ascii_case("foreignObject")
                {
                    return Err(SvgReject::Unsafe("script or foreignObject element"));
                }
                if root.is_none() {
                    if !local.eq_ignore_ascii_case("svg") {
                        return Err(SvgReject::NotSvg);
                    }
                    root = Some((0, 0));
                }
                let mut width = None;
                let mut height = None;
                let mut view_box = None;
                for attribute in start.attributes() {
                    let attribute =
                        attribute.map_err(|_| SvgReject::Unsafe("malformed attribute"))?;
                    check_attribute(&attribute, &mut nested_pixels)?;
                    if root == Some((0, 0)) {
                        let key = attribute.key.local_name();
                        let key: &str = key.as_ref();
                        let value = attribute
                            .normalized_value(quick_xml::XmlVersion::default())
                            .map_err(|_| SvgReject::Unsafe("attribute escape"))?;
                        if key == "width" {
                            width = length(&value);
                        } else if key == "height" {
                            height = length(&value);
                        } else if key == "viewBox" {
                            view_box = view_box_size(&value);
                        }
                    }
                }
                if root == Some((0, 0)) {
                    root = Some(match (width, height, view_box) {
                        (Some(w), Some(h), _) => (w, h),
                        (_, _, Some(vb)) => vb,
                        (Some(w), None, None) => (w, 0),
                        (None, Some(h), None) => (0, h),
                        (None, None, None) => (0, 0),
                    });
                    if root == Some((0, 0)) {
                        // Keep "root seen" distinct from "root with unknown size".
                        root = Some((0, u32::MAX));
                    }
                }
            }
            Event::Eof => {
                if depth != 0 {
                    return Err(SvgReject::Unsafe("unclosed element"));
                }
                break;
            }
            Event::End(_) => {
                if style_depth == Some(depth) {
                    check_css(&css)?;
                    css.clear();
                    style_depth = None;
                }
                depth = depth
                    .checked_sub(1)
                    .ok_or(SvgReject::Unsafe("unexpected closing element"))?;
            }
            Event::Text(text) => {
                if style_depth.is_some() {
                    css.push_str(&text.xml_content(quick_xml::XmlVersion::default()));
                }
            }
            Event::CData(text) => {
                if style_depth.is_some() {
                    css.push_str(&text.xml_content(quick_xml::XmlVersion::default()));
                }
            }
            Event::Comment(_) | Event::Decl(_) => {}
        }
    }
    match root {
        None => Err(SvgReject::NotSvg),
        Some((0, u32::MAX)) => Ok((0, 0)),
        Some(size) => Ok(size),
    }
}

fn check_attribute(attribute: &Attribute<'_>, nested_pixels: &mut u64) -> Result<(), SvgReject> {
    let key: &str = attribute.key.as_ref();
    let local = attribute.key.local_name();
    let local: &str = local.as_ref();
    if local.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("on")) {
        return Err(SvgReject::Unsafe("on* handler"));
    }
    let value = attribute
        .normalized_value(quick_xml::XmlVersion::default())
        .map_err(|_| SvgReject::Unsafe("attribute escape"))?;
    let compact: String = value
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact.starts_with("javascript:") {
        return Err(SvgReject::Unsafe("javascript: value"));
    }
    if local.eq_ignore_ascii_case("href") || key.eq_ignore_ascii_case("xlink:href") {
        let trimmed = value.trim();
        if !trimmed.starts_with('#') {
            check_nested_raster(trimmed, nested_pixels)?;
        }
    }
    let local = local.to_ascii_lowercase();
    if matches!(
        local.as_str(),
        "style" | "fill" | "stroke" | "filter" | "clip-path" | "mask"
    ) || local.starts_with("marker-")
    {
        check_css(&value)?;
    }
    Ok(())
}

fn check_nested_raster(uri: &str, nested_pixels: &mut u64) -> Result<(), SvgReject> {
    use super::{MAX_PIXELS, MediaType, sniff};
    let (header, payload) = uri
        .split_once(',')
        .ok_or(SvgReject::Unsafe("external href"))?;
    let header = header.to_ascii_lowercase();
    let mime = header
        .strip_prefix("data:")
        .and_then(|h| h.strip_suffix(";base64"))
        .ok_or(SvgReject::Unsafe("nested image encoding"))?;
    let kind = MediaType::ALL
        .into_iter()
        .find(|kind| *kind != MediaType::Svg && kind.mime() == mime)
        .ok_or(SvgReject::Unsafe("nested image type"))?;
    let bytes = decode_base64(payload).ok_or(SvgReject::Unsafe("nested image base64"))?;
    if sniff::sniff(&bytes) != sniff::Sniff::Image(kind) {
        return Err(SvgReject::Unsafe("nested image type mismatch"));
    }
    let (width, height) =
        sniff::dimensions(kind, &bytes).ok_or(SvgReject::Unsafe("nested image header"))?;
    let pixels = u64::from(width) * u64::from(height);
    *nested_pixels = nested_pixels
        .checked_add(pixels)
        .ok_or(SvgReject::Unsafe("nested image pixel cap"))?;
    if pixels > MAX_PIXELS || *nested_pixels > MAX_PIXELS {
        return Err(SvgReject::Unsafe("nested image pixel cap"));
    }
    Ok(())
}

/// Strict standard base64 with optional ASCII whitespace; invalid padding and nonzero pad
/// bits are rejected. Kept local to SVG data URIs to avoid adding a dependency for this rule.
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let input: Vec<u8> = input.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if input.is_empty() || !input.len().is_multiple_of(4) {
        return None;
    }
    let mut decoded = Vec::with_capacity(input.len() / 4 * 3);
    for (i, chunk) in input.as_chunks::<4>().0.iter().enumerate() {
        let a = digit(chunk[0])?;
        let b = digit(chunk[1])?;
        let last = (i + 1) * 4 == input.len();
        decoded.push((a << 2) | (b >> 4));
        if chunk[2] == b'=' {
            if !last || chunk[3] != b'=' || b & 15 != 0 {
                return None;
            }
            continue;
        }
        let c = digit(chunk[2])?;
        decoded.push((b << 4) | (c >> 2));
        if chunk[3] == b'=' {
            if !last || c & 3 != 0 {
                return None;
            }
        } else {
            decoded.push((c << 6) | digit(chunk[3])?);
        }
    }
    Some(decoded)
}

/// A reject check, not a CSS sanitizer. Strip comments and fold case/whitespace before
/// checking references. Refuse escapes rather than maintaining a second CSS tokenizer.
fn check_css(input: &str) -> Result<(), SvgReject> {
    let mut css = String::new();
    let mut rest = input;
    while let Some(start) = rest.find("/*") {
        css.push_str(&rest[..start]);
        rest = &rest[start + 2..];
        let end = rest.find("*/").ok_or(SvgReject::Unsafe("CSS comment"))?;
        rest = &rest[end + 2..];
    }
    css.push_str(rest);
    if css.contains('\\') {
        return Err(SvgReject::Unsafe("CSS escape"));
    }
    let css: String = css
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    if css.contains("@import") {
        return Err(SvgReject::Unsafe("CSS import"));
    }
    let mut rest = css.as_str();
    while let Some(start) = rest.find("url(") {
        rest = &rest[start + 4..];
        let end = rest.find(')').ok_or(SvgReject::Unsafe("CSS url"))?;
        let target = &rest[..end];
        let target = target
            .strip_prefix('\'')
            .and_then(|t| t.strip_suffix('\''))
            .or_else(|| target.strip_prefix('"').and_then(|t| t.strip_suffix('"')))
            .unwrap_or(target);
        if !target.starts_with('#') {
            return Err(SvgReject::Unsafe("external CSS url"));
        }
        rest = &rest[end + 1..];
    }
    Ok(())
}

fn predefined_entity(name: &str) -> bool {
    matches!(name, "amp" | "lt" | "gt" | "quot" | "apos") || name.starts_with('#')
}

/// The whole pixels of a CSS length in `px` or unitless; other units and percentages are
/// unknown (`None`).
fn length(value: &str) -> Option<u32> {
    let value = value.trim();
    let value = value.strip_suffix("px").unwrap_or(value).trim();
    let number: f64 = value.parse().ok()?;
    (number.is_finite() && number >= 0.0 && number < u32::MAX as f64)
        .then_some(number.ceil() as u32)
}

fn view_box_size(value: &str) -> Option<(u32, u32)> {
    let parts: Vec<f64> = value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    if parts.len() != 4 || parts.iter().any(|n| !n.is_finite()) {
        return None;
    }
    let (w, h) = (parts[2], parts[3]);
    (w >= 0.0 && h >= 0.0 && w < u32::MAX as f64 && h < u32::MAX as f64)
        .then_some((w.ceil() as u32, h.ceil() as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_logos_pass_with_their_size() {
        let logo = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="120px" height="40" viewBox="0 0 120 40"><defs><linearGradient id="g"/></defs><rect fill="url(#g)" width="120" height="40"/><use xlink:href="#g"/><a href="#top"><text>Team &amp; Co &#169;</text></a><image href="data:image/png;base64,iVBORw0KGgo="/></svg>"##;
        // Replace the old signature-only placeholder with a readable raster header.
        let logo = logo.replace(
            "iVBORw0KGgo=",
            &base64(&super::super::sniff::fixtures::png(1, 1)),
        );
        assert_eq!(check(logo.as_bytes()), Ok((120, 40)));
        assert_eq!(
            check(b"\xef\xbb\xbf<svg viewBox=\"0, 0, 300.5 150\"/>"),
            Ok((301, 150))
        );
        assert_eq!(
            check(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
            Ok((0, 0))
        );
        assert_eq!(check(b"<svg width=\"10%\" height=\"20\"/>"), Ok((0, 20)));
    }

    fn base64(bytes: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut result = String::new();
        for chunk in bytes.chunks(3) {
            let a = chunk[0];
            let b = *chunk.get(1).unwrap_or(&0);
            let c = *chunk.get(2).unwrap_or(&0);
            result.push(TABLE[(a >> 2) as usize] as char);
            result.push(TABLE[(((a & 3) << 4) | (b >> 4)) as usize] as char);
            result.push(if chunk.len() > 1 {
                TABLE[(((b & 15) << 2) | (c >> 6)) as usize] as char
            } else {
                '='
            });
            result.push(if chunk.len() > 2 {
                TABLE[(c & 63) as usize] as char
            } else {
                '='
            });
        }
        result
    }

    fn nested(kind: &str, bytes: &[u8]) -> String {
        format!("<image href=\"data:{kind};base64,{}\"/>", base64(bytes))
    }

    #[test]
    fn nested_raster_pixel_bomb_is_rejected() {
        let image = nested("image/png", &super::super::sniff::fixtures::png(8192, 8192));
        let doc = format!("<svg width='10' height='10'>{image}</svg>");
        assert!(matches!(check(doc.as_bytes()), Err(SvgReject::Unsafe(_))));
    }

    #[test]
    fn nested_raster_pixel_budget_is_cumulative() {
        let image = nested("image/png", &super::super::sniff::fixtures::png(4096, 2048));
        assert_eq!(
            check(format!("<svg width='10' height='10'>{image}{image}</svg>").as_bytes()),
            Ok((10, 10))
        );
        assert!(matches!(
            check(format!("<svg width='10' height='10'>{image}{image}{image}</svg>").as_bytes()),
            Err(SvgReject::Unsafe(_))
        ));
    }

    #[test]
    fn nested_svg_unknown_type_and_invalid_base64_are_rejected() {
        for image in [
            nested("image/svg+xml", b"<svg/>"),
            nested("image/bmp", b"BM1234567890"),
            "<image href='data:image/png;base64,!!!!'/>".to_owned(),
            "<image href='data:image/png;base64,iVBORw0KGgo='/>".to_owned(),
            "<image href='data:image/png;base64,iVBORw0KGgo'/>".to_owned(),
        ] {
            let doc = format!("<svg>{image}</svg>");
            assert!(
                matches!(check(doc.as_bytes()), Err(SvgReject::Unsafe(_))),
                "{image}"
            );
        }
    }

    #[test]
    fn small_nested_rasters_remain_accepted() {
        use super::super::sniff::fixtures;
        for (mime, bytes) in [
            ("image/png", fixtures::png(2, 3)),
            ("image/jpeg", fixtures::jpeg(2, 3)),
            ("image/gif", fixtures::gif(2, 3)),
            ("image/webp", fixtures::webp_vp8x(2, 3)),
            ("image/avif", fixtures::avif(2, 3)),
        ] {
            assert_eq!(
                check(
                    format!("<svg width='10' height='10'>{}</svg>", nested(mime, &bytes))
                        .as_bytes()
                ),
                Ok((10, 10))
            );
        }
    }

    #[test]
    fn unclosed_elements_are_rejected() {
        for doc in ["<svg>", "<svg><rect/>", "<svg width='2' height='2'><g>"] {
            assert!(
                matches!(check(doc.as_bytes()), Err(SvgReject::Unsafe(_))),
                "{doc}"
            );
        }
    }

    #[test]
    fn external_css_references_are_rejected_in_every_location() {
        for body in [
            "<style>@import 'other.css';</style>",
            "<style>@import url(https://img.test/a.css);</style>",
            "<style>rect {fill:url(https://img.test/a.svg#paint)}</style>",
            "<style><![CDATA[rect {fill:URL(//img.test/a.svg)}]]></style>",
            "<style>rect {fill:u<!-- split -->rl(https://img.test/a.svg)}</style>",
            "<rect style='fill:url(https://img.test/a.svg#paint)'/>",
            "<rect fill='url(other.svg#paint)'/>",
            "<rect stroke='url(//img.test/paint)'/>",
            "<rect filter='url(data:image/svg+xml;base64,AAAA)'/>",
            "<rect clip-path='url(https://img.test/clip)'/>",
            "<rect mask='url(https://img.test/mask)'/>",
            "<path marker-start='url(https://img.test/marker)'/>",
            "<path marker-mid='url(https://img.test/marker)'/>",
            "<path marker-end='url(https://img.test/marker)'/>",
            "<rect style='fill:u/**/rl(https://img.test/paint)'/>",
            "<rect style='fill:u&#114;l(https://img.test/paint)'/>",
            "<rect style='fill:u\\72l(https://img.test/paint)'/>",
        ] {
            let doc = format!("<svg>{body}</svg>");
            assert!(
                matches!(check(doc.as_bytes()), Err(SvgReject::Unsafe(_))),
                "{body}"
            );
        }
        assert_eq!(check(b"<svg><rect fill=\"url(#grad)\"/></svg>"), Ok((0, 0)));
        assert_eq!(check(b"<svg><style>rect { fill: url('#grad') }</style><rect style=\"stroke: URL( #grad )\"/></svg>"), Ok((0, 0)));
    }

    #[test]
    fn nested_style_elements_do_not_hide_outer_css() {
        let doc = b"<svg><style><style></style>@import 'other.css';</style></svg>";
        assert!(matches!(check(doc), Err(SvgReject::Unsafe(_))));
    }

    #[test]
    fn base64_decoder_checks_vectors_padding_and_whitespace() {
        for (encoded, decoded) in [
            ("Zg==", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYg==", "foob"),
            ("Zm9vYmE=", "fooba"),
            ("Zm9vYmFy", "foobar"),
            (" Zm9v\nYmFy\t", "foobar"),
        ] {
            assert_eq!(decode_base64(encoded).as_deref(), Some(decoded.as_bytes()));
        }
        for bad in [
            "", "Zg=", "Zg===", "=g==", "Zg=a", "Zg==AAAA", "Zh==", "Zm9=", "!!!!", "____",
        ] {
            assert_eq!(decode_base64(bad), None, "{bad}");
        }
        for len in 1..=256 {
            let bytes: Vec<u8> = (0..len).map(|n| n as u8).collect();
            assert_eq!(decode_base64(&base64(&bytes)), Some(bytes));
        }
    }

    #[test]
    fn every_reject_rule_fires() {
        for (name, doc) in [
            (
                "doctype",
                "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"x.dtd\"><svg/>",
            ),
            (
                "entity bomb",
                "<!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;\">]><svg><text>&b;</text></svg>",
            ),
            ("undeclared entity", "<svg><text>&bomb;</text></svg>"),
            ("script", "<svg><script>alert(1)</script></svg>"),
            ("SCRIPT", "<svg><SCRIPT/></svg>"),
            (
                "foreignObject",
                "<svg><foreignObject><body xmlns=\"http://www.w3.org/1999/xhtml\"/></foreignObject></svg>",
            ),
            ("onload", "<svg onload=\"alert(1)\"/>"),
            ("ONCLICK", "<svg><rect ONCLICK=\"x\"/></svg>"),
            (
                "external href",
                "<svg><image href=\"https://example.com/a.png\"/></svg>",
            ),
            (
                "external xlink:href",
                "<svg xmlns:xlink=\"http://www.w3.org/1999/xlink\"><use xlink:href=\"other.svg#a\"/></svg>",
            ),
            (
                "data text href",
                "<svg><image href=\"data:text/html;base64,PHN2Zz4=\"/></svg>",
            ),
            (
                "javascript",
                "<svg><a href=\"#x\" title=\" JaVa\tscript:alert(1)\"/></svg>",
            ),
            (
                "javascript href",
                "<svg><a href=\"javascript:alert(1)\"/></svg>",
            ),
            ("stylesheet pi", "<?xml-stylesheet href=\"x.css\"?><svg/>"),
            ("parse error", "<svg><rect></svg>"),
            ("unterminated", "<svg><rect"),
        ] {
            assert!(
                matches!(check(doc.as_bytes()), Err(SvgReject::Unsafe(_))),
                "{name}: {:?}",
                check(doc.as_bytes())
            );
        }
        assert_eq!(
            check(b"<svg>\xff\xfe</svg>"),
            Err(SvgReject::Unsafe("not UTF-8"))
        );
        assert_eq!(check(b"<html/>"), Err(SvgReject::NotSvg));
        assert_eq!(check(b"   "), Err(SvgReject::NotSvg));
    }
}
