//! SVG is rejected, not sanitised (ADR 0177 §4.5): parse with `quick-xml` and refuse on any
//! DOCTYPE or ENTITY declaration, a `script` or `foreignObject` element, an HTML element that
//! would break out of inlined SVG, any attribute whose name starts with `on`, an external
//! href, HTML URL attribute or CSS reference, an unchecked nested raster,
//! any `javascript:` value, a name, comment, CDATA section or processing instruction that an
//! HTML parser would split differently, non-UTF-8 input, unclosed elements, or any parse
//! error. Logos do not need script; one rule we can test beats a sanitiser we cannot.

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
                // HTML reads `<?…` as a bogus comment that ends at the first `>`.
                if pi.contains('>') {
                    return Err(SvgReject::Unsafe("processing instruction shape"));
                }
            }
            Event::Decl(decl) => {
                if decl.contains('>') {
                    return Err(SvgReject::Unsafe("processing instruction shape"));
                }
            }
            Event::Comment(comment) => {
                // HTML also ends a comment at `--!>` and reads `<!-->` and `<!--->` as
                // complete comments; XML ends one only at `-->` and forbids `--` inside.
                if comment.contains("--") || comment.starts_with('>') || comment.starts_with("->") {
                    return Err(SvgReject::Unsafe("comment shape"));
                }
                // Inlined as HTML, a comment or CDATA section inside an HTML element (any
                // child of `desc` or `title`) can end early: CDATA becomes a bogus comment
                // ending at the first `>`, and `style`/`title` text ends at `</style>` or
                // `</title>`. Without `<` inside, no tag can follow that early end.
                if comment.contains('<') {
                    return Err(SvgReject::Unsafe("markup in comment or CDATA"));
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
                if !is_xml_name(start.name().as_ref()) {
                    return Err(SvgReject::Unsafe("element name"));
                }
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
                if HTML_ELEMENTS
                    .iter()
                    .any(|name| local.eq_ignore_ascii_case(name))
                {
                    return Err(SvgReject::Unsafe("HTML element"));
                }
                let mut width = None;
                let mut height = None;
                let mut view_box = None;
                for attribute in start.attributes() {
                    let attribute =
                        attribute.map_err(|_| SvgReject::Unsafe("malformed attribute"))?;
                    check_attribute(&attribute, &mut nested_pixels, local)?;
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
                // Inlined as HTML, a `style` child of `desc` or `title` is raw text: its
                // comments, instructions, entities and child tags are all CSS there. Check
                // that raw text as well, for every `style` tag, whatever the context.
                // HTML ignores `/>` on `style`, so a self-closed one opens raw text too.
                if start.name().as_ref().eq_ignore_ascii_case("style") {
                    let from = usize::try_from(reader.buffer_position())
                        .map_err(|_| SvgReject::Unsafe("parse error"))?;
                    check_css(html_style_text(&text[from..]))?;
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
                if text.contains('<') {
                    return Err(SvgReject::Unsafe("markup in comment or CDATA"));
                }
                if style_depth.is_some() {
                    css.push_str(&text.xml_content(quick_xml::XmlVersion::default()));
                }
            }
        }
    }
    match root {
        None => Err(SvgReject::NotSvg),
        Some((0, u32::MAX)) => Ok((0, 0)),
        Some(size) => Ok(size),
    }
}

/// If the SVG text is ever parsed as HTML (inlined), these start tags end foreign content
/// and the rest parses as HTML: the HTML parsing spec's breakout list ("in foreign content",
/// plus `font` with `color`, `face` or `size`), then other HTML elements that fetch, frame or
/// run content. Matched by local name, so a prefix cannot hide one.
const HTML_ELEMENTS: &[&str] = &[
    "b",
    "big",
    "blockquote",
    "body",
    "br",
    "center",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "i",
    "img",
    "li",
    "listing",
    "menu",
    "meta",
    "nobr",
    "ol",
    "p",
    "pre",
    "ruby",
    "s",
    "small",
    "span",
    "strong",
    "strike",
    "sub",
    "sup",
    "table",
    "tt",
    "u",
    "ul",
    "var",
    "iframe",
    "object",
    "link",
    "base",
    "form",
    "input",
    "video",
    "audio",
    "source",
    "html",
    "frame",
    "frameset",
    "noscript",
    "template",
    "textarea",
    "select",
    "button",
    "applet",
    "param",
    "picture",
    "track",
    "math",
];

/// HTML attributes that load a URL and have no SVG meaning; a fragment is harmless.
const URL_ATTRIBUTES: &[&str] = &[
    "src",
    "data",
    "poster",
    "action",
    "formaction",
    "background",
    "codebase",
    "archive",
    "ping",
    "srcset",
    "imagesrcset",
];

fn check_attribute(
    attribute: &Attribute<'_>,
    nested_pixels: &mut u64,
    element: &str,
) -> Result<(), SvgReject> {
    let key: &str = attribute.key.as_ref();
    if !is_xml_name(key) {
        return Err(SvgReject::Unsafe("attribute name"));
    }
    let local = attribute.key.local_name();
    let local: &str = local.as_ref();
    if local.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("on")) {
        return Err(SvgReject::Unsafe("on* handler"));
    }
    if element.eq_ignore_ascii_case("font")
        && ["color", "face", "size"]
            .iter()
            .any(|name| local.eq_ignore_ascii_case(name))
    {
        return Err(SvgReject::Unsafe("HTML element"));
    }
    if local.eq_ignore_ascii_case("srcdoc") {
        return Err(SvgReject::Unsafe("non-SVG URL attribute"));
    }
    let value = attribute
        .normalized_value(quick_xml::XmlVersion::default())
        .map_err(|_| SvgReject::Unsafe("attribute escape"))?;
    if URL_ATTRIBUTES
        .iter()
        .any(|name| local.eq_ignore_ascii_case(name))
        && !value.trim().starts_with('#')
    {
        return Err(SvgReject::Unsafe("non-SVG URL attribute"));
    }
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
    let animation = ["set", "animate", "animateTransform", "animateMotion"]
        .iter()
        .any(|name| element.eq_ignore_ascii_case(name));
    if animation {
        if local == "attributename"
            && value
                .rsplit(':')
                .next()
                .is_some_and(|local| local.trim().eq_ignore_ascii_case("href"))
        {
            return Err(SvgReject::Unsafe("animated href"));
        }
        if local == "attributename"
            && value.rsplit(':').next().is_some_and(|local| {
                local
                    .trim()
                    .get(..2)
                    .is_some_and(|p| p.eq_ignore_ascii_case("on"))
            })
        {
            return Err(SvgReject::Unsafe("animated on* handler"));
        }
        if matches!(local.as_str(), "to" | "from" | "by" | "values") {
            check_css(&value)?;
        }
    }
    if matches!(
        local.as_str(),
        "style" | "fill" | "stroke" | "filter" | "clip-path" | "mask" | "cursor"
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

/// A reject check, not a CSS sanitizer. Check both comment-deleted and comment-as-space
/// forms so comments cannot hide a reference by joining or splitting function tokens, and
/// the raw form too: CSS opens a comment only outside strings and url tokens, so a `/*`
/// inside `"…"` or `url(…)` must not delete a live declaration. Over-refusing a genuine
/// comment that mentions `url(http…)` is acceptable for logos.
fn check_css(input: &str) -> Result<(), SvgReject> {
    let mut deleted = String::new();
    let mut spaced = String::new();
    let mut rest = input;
    while let Some(start) = rest.find("/*") {
        deleted.push_str(&rest[..start]);
        spaced.push_str(&rest[..start]);
        spaced.push(' ');
        rest = &rest[start + 2..];
        let end = rest.find("*/").ok_or(SvgReject::Unsafe("CSS comment"))?;
        rest = &rest[end + 2..];
    }
    deleted.push_str(rest);
    spaced.push_str(rest);
    check_css_form(deleted)?;
    check_css_form(spaced)?;
    check_css_form(input.to_owned())
}

/// Apply every rule to one comment-normalised form. Refuse escapes rather than
/// maintaining a second CSS tokenizer.
fn check_css_form(mut css: String) -> Result<(), SvgReject> {
    if css.contains('\\') {
        return Err(SvgReject::Unsafe("CSS escape"));
    }
    // Preserve whitespace until function-token boundaries have been checked: removing it
    // could join a preceding identifier to a forbidden function and hide the reference.
    css.make_ascii_lowercase();
    for function in [
        "image-set(",
        "-webkit-image-set(",
        "image(",
        "cross-fade(",
        "-webkit-cross-fade(",
        "src(",
    ] {
        if css.match_indices(function).any(|(start, _)| {
            css[..start].chars().next_back().is_none_or(|c| {
                !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || !c.is_ascii())
            })
        }) {
            return Err(SvgReject::Unsafe("CSS image function"));
        }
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

/// The text an HTML parser reads as CSS after a `style` start tag: everything up to the
/// first `</style` followed by whitespace, `/` or `>` (any case), or to the end.
fn html_style_text(rest: &str) -> &str {
    let mut from = 0;
    while let Some(found) = rest[from..].find("</") {
        let at = from + found;
        let name = &rest.as_bytes()[at + 2..];
        if name
            .get(..5)
            .is_some_and(|n| n.eq_ignore_ascii_case(b"style"))
            && matches!(
                name.get(5),
                Some(b'\t' | b'\n' | b'\x0c' | b'\r' | b' ' | b'/' | b'>')
            )
        {
            return &rest[..at];
        }
        from = at + 2;
    }
    rest
}

fn predefined_entity(name: &str) -> bool {
    matches!(name, "amp" | "lt" | "gt" | "quot" | "apos") || name.starts_with('#')
}

/// An XML 1.0 `Name` (`NameStartChar (NameChar)*`, colons allowed). quick-xml splits a tag
/// only at whitespace, so `img/src="…"` would otherwise be one element name, while HTML
/// reads `img` with a `src` attribute; a `Name` has no `/`, `=`, quote, `<`, `>` or space.
fn is_xml_name(name: &str) -> bool {
    fn start(c: char) -> bool {
        matches!(c,
            ':' | 'A'..='Z' | '_' | 'a'..='z'
            | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
            | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
            | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
            | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
    }
    let mut chars = name.chars();
    chars.next().is_some_and(start)
        && chars.all(|c| {
            start(c)
                || matches!(c,
                    '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
        })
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

    fn refused(svg: &str) -> bool {
        matches!(check(svg.as_bytes()), Err(SvgReject::Unsafe(_)))
    }

    #[test]
    fn comment_separated_image_function_in_style_attribute_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" style="mask:no-repeat/**/image-set('https://example.invalid/x.png' 1x)"/></svg>"#
        ));
    }

    #[test]
    fn comment_separated_image_function_in_style_element_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><style>rect{mask:no-repeat/**/image-set("https://example.invalid/x.png" 1x)}</style><rect width="10" height="10"/></svg>"#
        ));
    }

    #[test]
    fn ordinary_css_comments_identifiers_and_fragments_remain_accepted() {
        let svg = r##"<svg><style>.my-image{fill:url(#frag);/**/stroke:red}</style><rect fill="url(#frag)" style="--brand-image:1;/**/fill:url('#frag')"/></svg>"##;
        assert_eq!(check(svg.as_bytes()), Ok((0, 0)));
        assert!(check_css("fill:red;/* unterminated").is_err());
    }

    fn wrap(body: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">{body}</svg>"#
        )
    }

    #[test]
    fn comment_start_inside_css_string_or_url_does_not_hide_references() {
        let vectors = [
            wrap(
                r#"<rect width="10" height="10" style="fill:'/*';mask:url(https://example.invalid/x.svg#m);x:'*/'"/>"#,
            ),
            wrap(
                r#"<style>rect{fill:"/*";mask:url(https://example.invalid/x.svg#m);x:"*/"}</style><rect width="10" height="10"/>"#,
            ),
            wrap(
                r#"<style>rect{content:"/*";mask:image-set("https://example.invalid/x.png" 1x);x:"*/"}</style><rect width="10" height="10"/>"#,
            ),
            wrap(
                r#"<style>x{a:"/*"}@import url(https://example.invalid/x.css);y{b:"*/"}</style><rect width="10" height="10"/>"#,
            ),
            wrap(
                r#"<style>rect{mask:url(#a/*);fill:url(https://example.invalid/x.svg#p);stroke:url(#b*/)}</style><rect width="10" height="10"/>"#,
            ),
            wrap(
                r#"<rect><set attributeName="style" to="fill:'/*';mask:url(https://example.invalid/x.svg#m);x:'*/'"/></rect>"#,
            ),
        ];
        let accepted: Vec<&String> = vectors.iter().filter(|svg| !refused(svg)).collect();
        assert!(accepted.is_empty(), "accepted: {accepted:#?}");
    }

    #[test]
    fn html_breakout_vectors_are_refused() {
        for body in [
            r#"<img src="https://example.invalid/x.png"/>"#,
            r#"<embed src="https://example.invalid/x.swf"/>"#,
            r#"<div><iframe srcdoc="&lt;script&gt;top.alert(1)&lt;/script&gt;"/></div>"#,
        ] {
            assert!(refused(&wrap(body)), "{body}");
        }
    }

    #[test]
    fn html_breakout_elements_are_refused_by_local_name() {
        for body in [
            "<img/>",
            "<IMG/>",
            "<embed/>",
            "<div/>",
            "<p>text</p>",
            "<table/>",
            "<meta/>",
            "<body/>",
            "<iframe/>",
            "<object/>",
            "<math/>",
            r#"<x:img xmlns:x="http://www.w3.org/1999/xhtml"/>"#,
            r#"<x:Div xmlns:x="http://www.w3.org/1999/xhtml"><rect/></x:Div>"#,
            r#"<font face="Arial"/>"#,
            r#"<font COLOR="red"/>"#,
            r#"<font x:size="3" xmlns:x="urn:x"/>"#,
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe("HTML element")),
                "{body}"
            );
        }
        for body in [
            "<font/>",
            r#"<font horiz-adv-x="500"><font-face font-family="Brand"/><glyph unicode="a"/></font>"#,
            r#"<font-face font-family="Brand" font-size="12"/>"#,
            "<title>Team</title><desc>Logo</desc><metadata/><image/><text>Team</text>",
        ] {
            assert_eq!(check(wrap(body).as_bytes()), Ok((10, 10)), "{body}");
        }
    }

    #[test]
    fn non_svg_url_attributes_are_refused_unless_fragments() {
        for attribute in [
            "src",
            "data",
            "poster",
            "action",
            "formaction",
            "background",
            "codebase",
            "archive",
            "ping",
            "srcset",
            "imagesrcset",
            "SRC",
            "x:src",
        ] {
            assert_eq!(
                check(
                    wrap(&format!(
                        r#"<rect xmlns:x="urn:x" {attribute}="https://example.invalid/x"/>"#
                    ))
                    .as_bytes()
                ),
                Err(SvgReject::Unsafe("non-SVG URL attribute")),
                "{attribute}"
            );
            assert_eq!(
                check(wrap(&format!(r#"<rect xmlns:x="urn:x" {attribute}=" #a"/>"#)).as_bytes()),
                Ok((10, 10)),
                "{attribute}"
            );
        }
        assert_eq!(
            check(wrap(r##"<rect srcdoc="#a"/>"##).as_bytes()),
            Err(SvgReject::Unsafe("non-SVG URL attribute"))
        );
        assert_eq!(
            check(
                wrap(r#"<rect data-foo="https://example.invalid/x" data-src="x.png"/>"#).as_bytes()
            ),
            Ok((10, 10))
        );
    }

    /// R7-N1: XML ends a comment only at `-->` and a processing instruction at `?>`; HTML
    /// also ends a comment at `--!>`, reads `<!-->` and `<!--->` as complete comments, and
    /// ends `<?…` at the first `>`. Each shape hides a live tag from the XML rules.
    #[test]
    fn comment_and_instruction_shapes_that_end_early_in_html_are_refused() {
        for (body, reason) in [
            (
                r#"<!-- x --!><img src="https://example.invalid/x.png"/><!-- -->"#,
                "comment shape",
            ),
            (
                r#"<!--><img src="https://example.invalid/x.png"/> -->"#,
                "comment shape",
            ),
            (
                r#"<!---><img src="https://example.invalid/x.png"/> -->"#,
                "comment shape",
            ),
            ("<!-- a -- b -->", "comment shape"),
            ("<!-->-->", "comment shape"),
            (
                r#"<?x > <img src="https://example.invalid/x.png"/> ?>"#,
                "processing instruction shape",
            ),
            ("<?x a>b?>", "processing instruction shape"),
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe(reason)),
                "{body}"
            );
        }
        assert_eq!(
            check(
                br#"<?xml version="1.0" encoding="UTF-8" x="> <img src='https://example.invalid/x.png'/>"?><svg/>"#
            ),
            Err(SvgReject::Unsafe("processing instruction shape"))
        );
        assert_eq!(
            check(wrap("<!----><!-- a - b --><!-- - -->").as_bytes()),
            Ok((10, 10))
        );
    }

    /// Headers and metadata the common editors write keep passing: Illustrator's generator
    /// comment, XMP `<?xpacket?>` instructions and CSS block; Inkscape's comment, `sodipodi`
    /// and `inkscape` names and a prefixed `svg:` element.
    #[test]
    fn editor_exports_remain_accepted() {
        let illustrator = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Generator: Adobe Illustrator 27.0.0, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->\n<svg version=\"1.1\" id=\"Layer_1\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" x=\"0px\" y=\"0px\" viewBox=\"0 0 200 220\" style=\"enable-background:new 0 0 200 220;\" xml:space=\"preserve\">\n<style type=\"text/css\">\n\t.st0{fill:#1D428A;}\n</style>\n<metadata><?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Adobe XMP Core 9.0-c000\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\"/></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?></metadata>\n<path class=\"st0\" d=\"M0 0h200v220H0z\"/>\n</svg>\n";
        assert_eq!(check(illustrator.as_bytes()), Ok((200, 220)));
        let inkscape = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<!-- Created with Inkscape (http://www.inkscape.org/) -->\n<svg width=\"200\" height=\"220\" viewBox=\"0 0 200 220\" version=\"1.1\" id=\"svg1\" inkscape:version=\"1.3 (0e150ed6c4, 2023-07-21)\" sodipodi:docname=\"logo.svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:svg=\"http://www.w3.org/2000/svg\">\n<sodipodi:namedview id=\"namedview1\" pagecolor=\"#ffffff\" inkscape:zoom=\"1\"/>\n<defs id=\"defs1\"/>\n<g inkscape:label=\"Layer 1\" inkscape:groupmode=\"layer\" id=\"layer1\"><svg:rect width=\"10\" height=\"10\" style=\"fill:#1d428a\"/></g>\n</svg>\n";
        assert_eq!(check(inkscape.as_bytes()), Ok((200, 220)));
    }

    /// R7-N2: HTML ends a tag name at `/` and reads what follows as an attribute, so
    /// `<img/src="…"/>` is an `img` with `src`; quick-xml makes the whole run one element
    /// name with no attributes, which hid both from the element and attribute rules.
    #[test]
    fn names_that_are_not_xml_names_are_refused() {
        for body in [
            r#"<img/src="https://example.invalid/x.png"/>"#,
            r#"<embed/src="https://example.invalid/x.swf"/>"#,
            r#"<div/x="1"/><iframe/srcdoc="&lt;script&gt;top.alert(1)&lt;/script&gt;"/>"#,
            r#"<rect/src="https://example.invalid/x.png"/>"#,
            "<g/><rect/x/>",
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe("element name")),
                "{body}"
            );
        }
        for body in [
            r#"<rect x/src="https://example.invalid/x.png"/>"#,
            r#"<rect x="1" y/src="https://example.invalid/x.png"/>"#,
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe("attribute name")),
                "{body}"
            );
        }
        // An attribute glued to the previous value, or a lone `/` between attributes: HTML
        // reads `src` after the `/` either way. Refused whichever rule quick-xml leaves us.
        for body in [
            r#"<rect x="1"/src="https://example.invalid/x.png"/>"#,
            r#"<rect x="1" / src="https://example.invalid/x.png"/>"#,
        ] {
            assert!(refused(&wrap(body)), "{body}");
        }
        for name in [
            "img/src", "", "1a", "-a", ".a", "a b", "a=b", "a\"b", "a'b", "a<b", "a>b",
        ] {
            assert!(!is_xml_name(name), "{name:?}");
        }
        for name in [
            "svg:rect", "a:b:img", "_x", ":x", "x-1.2", "é", "x\u{B7}", "data-src",
        ] {
            assert!(is_xml_name(name), "{name:?}");
        }
        assert_eq!(
            check(
                wrap(r#"<svg:rect xmlns:svg="http://www.w3.org/2000/svg"/><sodipodi:namedview xmlns:sodipodi="urn:s"/><a:b:img xmlns:a="urn:a"/><é xml:lang="fr" data-x.y_z="1"/>"#)
                    .as_bytes()
            ),
            Ok((10, 10))
        );
    }

    /// R7-N3: `desc` and `title` are HTML integration points; inside them HTML turns
    /// `<image>` into `<img>`, which fetches `srcset` without `src`.
    #[test]
    fn srcset_in_an_integration_point_is_refused() {
        for body in [
            r#"<desc><image srcset="https://example.invalid/x.png 1x"/></desc>"#,
            r#"<title><image srcset="https://example.invalid/x.png"/></title>"#,
            r#"<image srcset="https://example.invalid/x.png 1x"/>"#,
            r#"<desc><image imagesrcset="https://example.invalid/x.png 1x"/></desc>"#,
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe("non-SVG URL attribute")),
                "{body}"
            );
        }
    }

    /// R7-F1 (builder-found, same class as R7-N1): any child of `desc` or `title` becomes an
    /// HTML element when inlined, and inside it CDATA is a bogus comment ending at the first
    /// `>`, while HTML `style`/`title` text runs to the first `</style>` or `</title>`. Each
    /// vector gives a live `img src` in Chrome 156; quick-xml sees only text or a comment.
    #[test]
    fn markup_inside_comments_and_cdata_is_refused() {
        for body in [
            r#"<desc><g><![CDATA[><img src="https://example.invalid/x.png"/>]]></g></desc>"#,
            r#"<desc><style><![CDATA[</style><img src="https://example.invalid/x.png"/>]]></style></desc>"#,
            r#"<desc><title><![CDATA[</title><img src="https://example.invalid/x.png"/>]]></title></desc>"#,
            r#"<desc><style><!-- </style><img src="https://example.invalid/x.png"/> --></style></desc>"#,
            // Inert in HTML today (the current node is the SVG `desc`), refused anyway: the
            // rule does not track HTML's insertion context.
            r#"<desc><![CDATA[<img src="https://example.invalid/x.png">]]></desc>"#,
            "<!-- <b> -->",
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe("markup in comment or CDATA")),
                "{body}"
            );
        }
        assert_eq!(
            check(
                wrap("<style><![CDATA[g > rect{fill:red}]]></style><desc><![CDATA[a > b & c]]></desc><!-- a > b -->")
                    .as_bytes()
            ),
            Ok((10, 10))
        );
    }

    /// R8-N1: inlined as HTML, a `style` child of `desc` or `title` is an HTML `style`,
    /// raw text up to `</style>`, so an XML comment, processing instruction, entity or
    /// child tag inside it is literal CSS there. Chrome 156 fetched the comment and PI
    /// vectors from a loopback test server; quick-xml hands none of that text to CSS.
    #[test]
    fn comments_inside_style_are_checked_as_html_css() {
        for (body, reason) in [
            (
                r#"<desc><style><!-- @import "https://example.invalid/x.css"; --></style></desc>"#,
                "CSS import",
            ),
            (
                "<desc><style><!-- body{background:url(https://example.invalid/x.png)} --></style></desc>",
                "external CSS url",
            ),
            (
                "<title><style><!-- @import url(https://example.invalid/x.css); --></style></title>",
                "CSS import",
            ),
            // Inert in HTML (an SVG `style` holding a comment node), refused anyway: the
            // rule does not track HTML's insertion context.
            (
                "<style><!-- body{background:url(https://example.invalid/x.png)} --></style>",
                "external CSS url",
            ),
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe(reason)),
                "{body}"
            );
        }
    }

    #[test]
    fn instructions_inside_style_are_checked_as_html_css() {
        for (body, reason) in [
            (
                "<desc><style><?x {} body{background:url(https://example.invalid/x.png)} ?></style></desc>",
                "external CSS url",
            ),
            (
                r#"<desc><style><?x @import "https://example.invalid/x.css"; ?></style></desc>"#,
                "CSS import",
            ),
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe(reason)),
                "{body}"
            );
        }
    }

    /// The same raw text also carries child tags and their attribute values (a newline
    /// ends a CSS string, so the rest of the value is CSS rules) and undecoded entities,
    /// and every `style` start tag opens raw text again after an earlier `</style>`.
    #[test]
    fn style_raw_text_is_checked_from_every_style_start_tag() {
        for (body, reason) in [
            (
                "<desc><style><g id=\"a\n{} body{background:url(https://example.invalid/x.png)}\"/></style></desc>",
                "external CSS url",
            ),
            (
                r#"<desc><style><style></style><style><!-- @import "https://example.invalid/x.css"; --></style></style></desc>"#,
                "CSS import",
            ),
            (
                "<desc><style>rect{fill:url(&#35;a)}</style></desc>",
                "external CSS url",
            ),
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe(reason)),
                "{body}"
            );
        }
        assert_eq!(html_style_text("a</stylex>b</STYLE\t>c"), "a</stylex>b");
        assert_eq!(html_style_text("a</style"), "a</style");
        for body in [
            "<style>/* a > b */ rect{fill:red}</style><rect/>",
            "<style><![CDATA[ g > rect {fill:#1d428a} ]]></style>",
            "<style>g &gt; rect{fill:url(#a)}</style>",
            "<desc><style>rect{fill:red}</style></desc>",
            "<desc><style></style>plain text</desc>",
            "<desc><style/></desc>",
        ] {
            assert_eq!(check(wrap(body).as_bytes()), Ok((10, 10)), "{body}");
        }
    }

    /// HTML ignores `/>` on a `style` start tag: everything after `<style/>` up to the next
    /// `</style>` (or the end) is CSS. Chrome 156 fetched the first two.
    #[test]
    fn self_closed_style_text_is_checked_as_html_css() {
        for (body, reason) in [
            (
                r#"<desc><style/>@import "https://example.invalid/x.css";</desc>"#,
                "CSS import",
            ),
            (
                "<desc><style/>body{background:url(https://example.invalid/x.png)}</desc>",
                "external CSS url",
            ),
            (
                "<desc><style/><![CDATA[{} body{background:url(https://example.invalid/x.png)}]]></desc>",
                "external CSS url",
            ),
        ] {
            assert_eq!(
                check(wrap(body).as_bytes()),
                Err(SvgReject::Unsafe(reason)),
                "{body}"
            );
        }
    }

    #[test]
    fn style_attribute_image_set_string_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" style="mask-image:image-set('https://example.invalid/x.png' 1x)"/></svg>"#
        ));
    }

    #[test]
    fn style_element_image_set_string_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><style>rect{mask-image:-webkit-image-set("https://example.invalid/x.png" 1x)}</style><rect width="10" height="10"/></svg>"#
        ));
    }

    #[test]
    fn prefixed_animation_href_target_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:x="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10"><set attributeName="x:href" to="https://example.invalid/x.png"/></image></svg>"#
        ));
    }

    #[test]
    fn animation_href_local_part_is_trimmed_and_case_insensitive() {
        for element in ["set", "animate", "animateTransform", "animateMotion"] {
            for target in ["HREF", " xlink:href ", "x:href", "x: HREF ", "a:b:href"] {
                assert!(
                    refused(&format!(
                        "<svg><{element} attributeName='{target}' to='#local'/></svg>"
                    )),
                    "{element}: {target}"
                );
            }
            for target in ["opacity", "x:opacity"] {
                assert_eq!(
                    check(
                        format!("<svg><{element} attributeName='{target}' to='1'/></svg>")
                            .as_bytes()
                    ),
                    Ok((0, 0))
                );
            }
        }
    }

    #[test]
    fn smil_set_href_external_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image width="10" height="10"><set attributeName="href" to="https://example.invalid/x.png"/></image></svg>"#
        ));
    }

    #[test]
    fn smil_animate_fill_external_url_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"><animate attributeName="fill" values="url(https://example.invalid/p.svg#g)"/></rect></svg>"#
        ));
    }

    #[test]
    fn cursor_attribute_external_url_is_refused() {
        assert!(refused(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" cursor="url(https://example.invalid/c.png), auto"/></svg>"#
        ));
    }

    #[test]
    fn image_functions_are_refused_as_case_insensitive_tokens() {
        for name in ["image-set", "-webkit-image-set", "image", "cross-fade"] {
            for prefix in ["", " ", ",", ":", "(", ";", "!"] {
                let css = format!("{prefix}{}('remote.png')", name.to_ascii_uppercase());
                assert!(check_css(&css).is_err(), "{css}");
            }
            assert!(check_css(&format!("custom-{name}(value)")).is_ok());
            assert!(check_css(&format!("my_{name}(value)")).is_ok());
            assert!(check_css(&format!("é{name}(value)")).is_ok());
        }
        assert!(check_css("mask-image:im/**/age-set('remote.png' 1x)").is_err());
    }

    #[test]
    fn src_and_webkit_cross_fade_functions_are_refused_as_tokens() {
        assert!(refused(&wrap(
            r#"<rect width="10" height="10" style="mask:src('https://example.invalid/x.png')"/>"#
        )));
        assert!(refused(&wrap(
            r#"<rect width="10" height="10" style="mask:-webkit-cross-fade('a.png', 'b.png', 50%)"/>"#
        )));
        for name in ["src", "-webkit-cross-fade"] {
            for prefix in ["", " ", ",", ":", "(", ";", "!"] {
                let css = format!("{prefix}{}('remote.png')", name.to_ascii_uppercase());
                assert!(check_css(&css).is_err(), "{css}");
            }
            assert!(check_css(&format!("custom-{name}(value)")).is_ok());
            assert!(check_css(&format!("my_{name}(value)")).is_ok());
            assert!(check_css(&format!("é{name}(value)")).is_ok());
        }
        assert!(check_css("mysrc(value)").is_ok());
    }

    #[test]
    fn animated_on_handler_targets_are_refused() {
        for element in ["set", "animate", "animateTransform", "animateMotion"] {
            for target in ["onload", "x:onclick", " ONCLICK ", "a: OnMouseOver"] {
                assert_eq!(
                    check(
                        format!("<svg><{element} attributeName='{target}' to='alert(1)'/></svg>")
                            .as_bytes()
                    ),
                    Err(SvgReject::Unsafe("animated on* handler")),
                    "{element}: {target}"
                );
            }
            assert_eq!(
                check(format!("<svg><{element} attributeName='opacity' to='1'/></svg>").as_bytes()),
                Ok((0, 0))
            );
        }
    }

    #[test]
    fn animations_refuse_reference_targets_and_check_every_value_attribute() {
        for element in ["set", "animate", "animateTransform", "animateMotion"] {
            for target in ["href", "xlink:href"] {
                assert!(refused(&format!(
                    "<svg><{element} attributeName='{target}' to='#local'/></svg>"
                )));
            }
            for key in ["to", "from", "by", "values"] {
                assert!(refused(&format!(
                    "<svg><{element} attributeName='fill' {key}='url(remote.svg#paint)'/></svg>"
                )));
            }
        }
    }

    #[test]
    fn safe_animation_and_fragment_references_remain_accepted() {
        assert_eq!(
            check(b"<svg><animate attributeName='opacity' values='0;1'/></svg>"),
            Ok((0, 0))
        );
        assert_eq!(check(b"<svg><animate attributeName='fill' to='url(#frag)'/><rect cursor='url(#frag), auto'/></svg>"), Ok((0, 0)));
    }

    #[test]
    fn fixture_logos_remain_accepted() {
        macro_rules! logo {
            ($path:literal) => {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../fixtures/basketball-ograf-package/",
                    $path
                ))
                .as_slice()
            };
        }
        for bytes in [
            logo!("_dev/shared/assets/home-logo.svg"),
            logo!("_dev/shared/assets/away-logo.svg"),
            logo!("bball-lower-third/assets/home-logo.svg"),
            logo!("bball-lower-third/assets/away-logo.svg"),
            logo!("bball-sponsor-bug/assets/home-logo.svg"),
            logo!("bball-sponsor-bug/assets/away-logo.svg"),
            logo!("bball-ticker/assets/home-logo.svg"),
            logo!("bball-ticker/assets/away-logo.svg"),
            logo!("bball-scorebug/assets/home-logo.svg"),
            logo!("bball-scorebug/assets/away-logo.svg"),
            logo!("bball-stat-card/assets/home-logo.svg"),
            logo!("bball-stat-card/assets/away-logo.svg"),
            logo!("bball-matchup/assets/home-logo.svg"),
            logo!("bball-matchup/assets/away-logo.svg"),
        ] {
            assert_eq!(check(bytes), Ok((200, 220)));
        }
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
