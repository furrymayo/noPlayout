//! Pinned-link images over HTTP (ADR 0177 §7, §8): the `/media/` route's name validation and
//! headers, the media list/refresh/use-previous routes and the launch-token-only LAN approval.

use super::rig::*;
use crate::media::MediaType;
use crate::media::sniff::fixtures::{png, svg};
use crate::media::store::MediaStore;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn media_route_validates_the_name_and_serves_immutable_nosniff_files() {
    let h = HttpRig::start().await;
    let store = MediaStore::new(Arc::new(crate::settings::fs::RealFs), &h.rig.dir);
    let logo = png(8, 8);
    let sha = store.write(&logo, MediaType::Png).unwrap();
    let mark = svg(10, 10, "<rect/>");
    let svg_sha = store.write(&mark, MediaType::Svg).unwrap();

    let r = h.get(&format!("/media/{sha}.png")).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type").as_deref(), Some("image/png"));
    assert_eq!(
        r.header("cache-control").as_deref(),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert!(r.header("content-security-policy").is_none());
    // The rig reads bodies as lossy text; the length and the SVG below prove the bytes.
    assert_eq!(
        r.header("content-length").as_deref(),
        Some(logo.len().to_string().as_str())
    );

    // SVG adds the sandboxing policy (§7).
    let r = h.get(&format!("/media/{svg_sha}.svg")).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type").as_deref(), Some("image/svg+xml"));
    assert_eq!(
        r.header("content-security-policy").as_deref(),
        Some("default-src 'none'; style-src 'unsafe-inline'; sandbox")
    );
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert_eq!(r.raw.as_bytes(), mark.as_slice());

    // HEAD: the same headers, no body.
    let r = h.req("HEAD", &format!("/media/{sha}.png"), None).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type").as_deref(), Some("image/png"));
    assert_eq!(
        r.header("x-content-type-options").as_deref(),
        Some("nosniff")
    );
    assert!(r.raw.is_empty(), "{:?}", r.raw.len());

    // Only `<64 lowercase hex>.<sniffed ext>` names, and only files that exist.
    for bad in [
        format!("/media/{}.png", sha.to_uppercase()),
        format!("/media/{sha}.exe"),
        format!("/media/{sha}.PNG"),
        format!("/media/{sha}"),
        format!("/media/{}.png", &sha[..63]),
        format!("/media/{}.jpg", sha), // right hash, no such store file
        format!("/media/{}.png", "0".repeat(64)),
        format!("/media/..%2F{sha}.png"),
        "/media/".to_owned(),
        format!("/media/{sha}.png/extra"),
    ] {
        let r = h.get(&bad).await;
        assert_eq!(r.status, 404, "{bad}: {r:?}");
    }
    // Other methods never reach the file.
    let r = h.post(&format!("/media/{sha}.png"), None).await;
    assert_eq!(r.status, 405, "{r:?}");
}
