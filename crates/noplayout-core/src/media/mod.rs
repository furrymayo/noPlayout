//! Pinned-link images (D-064, ADR 0177): the guarded fetcher (§4), its destination classifier
//! (§4.3) and LAN approval matching (§5), the magic-byte sniffer with header dimension readers
//! (§4.5), the SVG reject rules (§4.5) and the content-addressed store under `<data>/media/`
//! (§2.5). Nothing here touches the show, the host bus or the renderer; the playout actor
//! schedules fetches off its loop and takes their results back as messages, so no network I/O
//! ever runs on a delivery path (§3.4).

pub mod address;
pub mod fetch;
pub mod sniff;
pub mod store;
pub mod svg;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Body cap for raster images, counted on the bytes read, never on `Content-Length` (§4.5).
pub const MAX_BYTES: usize = 16 * 1024 * 1024;
/// Body cap for SVG documents (§4.5).
pub const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;
/// `width × height` above this is "too large" (§4.5; the ADR 0143 §10 raster limit).
pub const MAX_PIXELS: u64 = 16_777_216;
/// A side above this carries the soft "large image" warning for the 8 GB M2 (§4.5).
pub const LARGE_SIDE: u32 = 2048;
/// Redirect hops followed at most (§4.4).
pub const MAX_REDIRECTS: u32 = 5;
/// Connect timeout per hop (§4.2).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Total time for one fetch, every hop included (§4.2).
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(20);
/// At most this many fetches in flight, engine-wide (§4.6).
pub const MAX_IN_FLIGHT: usize = 4;
/// At most this many fetches in flight per host (§4.6).
pub const MAX_IN_FLIGHT_PER_HOST: usize = 2;

/// The image types the store accepts (§4.5), sniffed from magic bytes; `Content-Type` is never
/// consulted. The serialized name is the pin's `mediaType`; the extension names the store file.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Png,
    Jpeg,
    Gif,
    Webp,
    Avif,
    Svg,
}

impl MediaType {
    pub const ALL: [MediaType; 6] = [
        MediaType::Png,
        MediaType::Jpeg,
        MediaType::Gif,
        MediaType::Webp,
        MediaType::Avif,
        MediaType::Svg,
    ];
    /// The store file extension (§2.5, §7).
    pub fn ext(self) -> &'static str {
        match self {
            MediaType::Png => "png",
            MediaType::Jpeg => "jpg",
            MediaType::Gif => "gif",
            MediaType::Webp => "webp",
            MediaType::Avif => "avif",
            MediaType::Svg => "svg",
        }
    }
    /// The `Content-Type` the media route serves (§7).
    pub fn mime(self) -> &'static str {
        match self {
            MediaType::Png => "image/png",
            MediaType::Jpeg => "image/jpeg",
            MediaType::Gif => "image/gif",
            MediaType::Webp => "image/webp",
            MediaType::Avif => "image/avif",
            MediaType::Svg => "image/svg+xml",
        }
    }
    /// The pin's `mediaType` string.
    pub fn name(self) -> &'static str {
        match self {
            MediaType::Png => "png",
            MediaType::Jpeg => "jpeg",
            MediaType::Gif => "gif",
            MediaType::Webp => "webp",
            MediaType::Avif => "avif",
            MediaType::Svg => "svg",
        }
    }
    pub fn from_ext(ext: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.ext() == ext)
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// What the API, events and the UI learn about a failed fetch: a category only, never a body
/// or a resolved address (§4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCategory {
    Unreachable,
    Timeout,
    BlockedAddress,
    LanNotApproved,
    NotAnImage,
    TooLarge,
    UnsafeSvg,
    Tls,
    HttpStatus,
}

impl ErrorCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCategory::Unreachable => "unreachable",
            ErrorCategory::Timeout => "timeout",
            ErrorCategory::BlockedAddress => "blockedAddress",
            ErrorCategory::LanNotApproved => "lanNotApproved",
            ErrorCategory::NotAnImage => "notAnImage",
            ErrorCategory::TooLarge => "tooLarge",
            ErrorCategory::UnsafeSvg => "unsafeSvg",
            ErrorCategory::Tls => "tls",
            ErrorCategory::HttpStatus => "httpStatus",
        }
    }
    /// A refusal the resolver or the classifier made (§5.4): the address itself is the problem,
    /// and approving the host (for `lanNotApproved`) is what clears it.
    pub fn is_refusal(self) -> bool {
        matches!(
            self,
            ErrorCategory::BlockedAddress | ErrorCategory::LanNotApproved
        )
    }
    /// Without a saved copy, these blank the field at delivery (§3.1, §5.4): a refused address,
    /// and bytes the fetcher just rejected, which must not reach CEF either (a pixel bomb is an
    /// air risk on the 8 GB M2). `unreachable`, `timeout`, `tls` and `httpStatus` keep passing
    /// the URL through: the website may still answer the renderer.
    pub fn blanks_without_copy(self) -> bool {
        matches!(
            self,
            ErrorCategory::BlockedAddress
                | ErrorCategory::LanNotApproved
                | ErrorCategory::NotAnImage
                | ErrorCategory::TooLarge
                | ErrorCategory::UnsafeSvg
        )
    }
}

/// What a log line may say about a link (§4.7): `scheme://host[:port]/path`, never the
/// userinfo, the query string or the fragment. The port only when the link spells one.
pub fn log_target(url: &url::Url) -> String {
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    format!(
        "{}://{}{port}{}",
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.path()
    )
}

/// [`log_target`] for a pin key (a serialized link); anything else is named as such.
pub fn loggable(url_key: &str) -> String {
    parse_link(url_key).map_or_else(|| "<not a link>".to_owned(), |u| log_target(&u))
}

impl std::fmt::Display for ErrorCategory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Rule 1.2: a value is a link when it parses (WHATWG) as an absolute `http` or `https` URL.
pub fn parse_link(value: &str) -> Option<url::Url> {
    let url = url::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some()).then_some(url)
}

/// The pin key of a link: the parser's serialization, so `HTTPS://Example.com/a.png` and
/// `https://example.com/a.png` share one pin (§1.2). `None` for anything that is not a link.
pub fn link_key(value: &str) -> Option<String> {
    parse_link(value).map(|u| u.to_string())
}

/// Lowercase hex SHA-256 of `bytes`: the store's file name and the pin's identity (§2.5).
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A 64-character lowercase hex SHA-256 (the only shape the store and the route accept, §7).
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
