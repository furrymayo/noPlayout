//! SVG is rejected, not sanitised (ADR 0177 §4.5): parse with `quick-xml` and refuse on any
//! DOCTYPE or ENTITY declaration, a `script` or `foreignObject` element, any attribute whose
//! name starts with `on`, any `href` / `xlink:href` that is not a `#fragment` or a
//! `data:image/` URI, any `javascript:` value, non-UTF-8 input, or any parse error. Logos do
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
    loop {
        let event = reader
            .read_event()
            .map_err(|_| SvgReject::Unsafe("parse error"))?;
        match event {
            Event::DocType(_) => return Err(SvgReject::Unsafe("DOCTYPE")),
            Event::GeneralRef(entity) => {
                if !predefined_entity(&entity) {
                    return Err(SvgReject::Unsafe("entity reference"));
                }
            }
            Event::PI(pi) => {
                if pi.target().eq_ignore_ascii_case("xml-stylesheet") {
                    return Err(SvgReject::Unsafe("stylesheet instruction"));
                }
            }
            Event::Start(start) | Event::Empty(start) => {
                let local = start.local_name();
                let local: &str = local.as_ref();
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
                    check_attribute(&attribute)?;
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
            Event::Eof => break,
            Event::End(_)
            | Event::Text(_)
            | Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_) => {}
        }
    }
    match root {
        None => Err(SvgReject::NotSvg),
        Some((0, u32::MAX)) => Ok((0, 0)),
        Some(size) => Ok(size),
    }
}

fn check_attribute(attribute: &Attribute<'_>) -> Result<(), SvgReject> {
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
        if !(trimmed.starts_with('#')
            || trimmed
                .get(..11)
                .is_some_and(|p| p.eq_ignore_ascii_case("data:image/")))
        {
            return Err(SvgReject::Unsafe("external href"));
        }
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
