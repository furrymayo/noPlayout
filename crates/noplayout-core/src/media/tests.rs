//! Fetcher tests (ADR 0177 §10): local servers on loopback behind an injected resolver. The
//! guard's test exemption is one exact `SocketAddr` (the exempt server), so every refusal test
//! points at a DIFFERENT listener and asserts that listener saw zero TCP connections.

use super::address::AddressClass;
use super::fetch::{FetchError, FetchRequest, Fetched, Fetcher, Outcome, TestAddress};
use super::sniff::fixtures::{gif, jpeg, png, svg};
use super::testing::{MapLookup, Probe, Server};
use super::{ErrorCategory, MAX_BYTES, MAX_SVG_BYTES, MediaType};
use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::Ordering;

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn exempt(server: &Server, class: AddressClass) -> Option<TestAddress> {
    Some(TestAddress {
        addr: server.addr,
        class,
    })
}

fn public_fetcher(server: &Server) -> Fetcher {
    Fetcher::for_test(
        MapLookup::with("img.test", vec![vec![LO]]),
        exempt(server, AddressClass::Public),
    )
}

async fn fetch(fetcher: &Fetcher, url: &str, lan_hosts: &[&str]) -> Result<Outcome, FetchError> {
    fetcher
        .fetch(FetchRequest {
            url: url::Url::parse(url).unwrap(),
            lan_hosts: lan_hosts.iter().map(|s| (*s).to_owned()).collect(),
            validators: None,
        })
        .await
}

fn category(result: &Result<Outcome, FetchError>) -> Option<ErrorCategory> {
    result.as_ref().err().map(|e| e.category)
}

fn fetched(result: Result<Outcome, FetchError>) -> Fetched {
    match result {
        Ok(Outcome::Fetched(f)) => f,
        other => panic!("expected a fetched image, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn fetch_ok_png_jpeg_gif_and_svg_with_type_size_and_validators() {
    let server = Server::start().await;
    server.image("/logo.png", png(640, 480), "application/octet-stream");
    server.image("/photo.jpg", jpeg(1920, 1080), "image/jpeg");
    server.image("/anim.gif", gif(16, 9), "text/plain");
    server.image("/logo.svg", svg(120, 40, "<rect/>"), "image/svg+xml");
    let fetcher = public_fetcher(&server);
    let base = format!("http://img.test:{}", server.addr.port());
    let image = fetched(fetch(&fetcher, &format!("{base}/logo.png"), &[]).await);
    assert_eq!(
        (image.media_type, image.width, image.height, image.hops),
        (MediaType::Png, 640, 480, 0)
    );
    assert_eq!(image.bytes, png(640, 480));
    assert_eq!(image.etag.as_deref(), Some("\"v1\""));
    assert_eq!(
        image.last_modified.as_deref(),
        Some("Sat, 13 Dec 2026 10:00:00 GMT")
    );
    let image = fetched(fetch(&fetcher, &format!("{base}/photo.jpg"), &[]).await);
    assert_eq!(
        (image.media_type, image.width, image.height),
        (MediaType::Jpeg, 1920, 1080)
    );
    let image = fetched(fetch(&fetcher, &format!("{base}/anim.gif"), &[]).await);
    assert_eq!(
        (image.media_type, image.width, image.height),
        (MediaType::Gif, 16, 9)
    );
    let image = fetched(fetch(&fetcher, &format!("{base}/logo.svg"), &[]).await);
    assert_eq!(
        (image.media_type, image.width, image.height),
        (MediaType::Svg, 120, 40)
    );
    // The pin key is case-insensitive in scheme and host (§1.2).
    assert_eq!(
        super::link_key(&format!("HTTP://IMG.test:{}/logo.png", server.addr.port())),
        Some(format!("{base}/logo.png"))
    );
    assert_eq!(super::link_key("data:image/png;base64,AAAA"), None);
    assert_eq!(super::link_key("logos/home.png"), None);
    assert_eq!(super::link_key("ftp://img.test/a.png"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn conditional_revalidation_sends_validators_and_reads_304_as_not_modified() {
    let server = Server::start().await;
    server.route("/logo.png", |headers| {
        if headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            == Some("\"v1\"")
        {
            Response::builder()
                .status(StatusCode::NOT_MODIFIED)
                .body(Body::empty())
                .unwrap()
        } else {
            Response::builder()
                .header(header::ETAG, "\"v1\"")
                .body(Body::from(png(1, 1)))
                .unwrap()
        }
    });
    let fetcher = public_fetcher(&server);
    let url = url::Url::parse(&format!("http://img.test:{}/logo.png", server.addr.port())).unwrap();
    let outcome = fetcher
        .fetch(FetchRequest {
            url: url.clone(),
            lan_hosts: vec![],
            validators: Some(super::fetch::Validators {
                etag: Some("\"v1\"".into()),
                last_modified: Some("Sat, 13 Dec 2026 10:00:00 GMT".into()),
            }),
        })
        .await;
    assert_eq!(outcome, Ok(Outcome::NotModified));
    let sent = &server.hits("/logo.png")[0];
    assert_eq!(sent.get(header::IF_NONE_MATCH).unwrap(), "\"v1\"");
    assert_eq!(
        sent.get(header::IF_MODIFIED_SINCE).unwrap(),
        "Sat, 13 Dec 2026 10:00:00 GMT"
    );
    // A stale validator gets the body again.
    let outcome = fetcher
        .fetch(FetchRequest {
            url,
            lan_hosts: vec![],
            validators: Some(super::fetch::Validators {
                etag: Some("\"v0\"".into()),
                last_modified: None,
            }),
        })
        .await;
    assert!(matches!(outcome, Ok(Outcome::Fetched(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn unreachable_hosts_and_refused_connections_are_categories() {
    let server = Server::start().await;
    let fetcher = Fetcher::for_test(
        MapLookup::with("img.test", vec![vec![LO]]),
        exempt(&server, AddressClass::Public),
    );
    let r = fetch(&fetcher, "http://unknown.test/x.png", &[]).await;
    assert_eq!(category(&r), Some(ErrorCategory::Unreachable));
    // A closed port on the exempt address: the connection is refused.
    let closed = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let fetcher = Fetcher::for_test(
        MapLookup::with("img.test", vec![vec![LO]]),
        Some(TestAddress {
            addr: closed,
            class: AddressClass::Public,
        }),
    );
    let r = fetch(
        &fetcher,
        &format!("http://img.test:{}/x.png", closed.port()),
        &[],
    )
    .await;
    assert!(
        matches!(
            category(&r),
            Some(ErrorCategory::Unreachable | ErrorCategory::Timeout)
        ),
        "{r:?}"
    );
    // A 404 is an HTTP status, nothing else.
    let fetcher = public_fetcher(&server);
    let r = fetch(
        &fetcher,
        &format!("http://img.test:{}/missing.png", server.addr.port()),
        &[],
    )
    .await;
    assert_eq!(
        r,
        Err(FetchError {
            category: ErrorCategory::HttpStatus,
            status: Some(404),
            hops: 0,
            approval_host: None,
        })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn oversize_is_counted_on_the_stream_not_on_content_length() {
    let server = Server::start().await;
    // A PNG header followed by an endless body with no Content-Length: the stream decides.
    server.route("/big.png", |_| {
        let head = png(16, 16);
        let stream = futures_util::stream::iter(
            std::iter::once(Ok::<_, std::io::Error>(axum::body::Bytes::from(head))).chain(
                (0..MAX_BYTES / (256 * 1024) + 2)
                    .map(|_| Ok(axum::body::Bytes::from(vec![0u8; 256 * 1024]))),
            ),
        );
        Response::builder()
            .header(header::CONTENT_TYPE, "image/png")
            .body(Body::from_stream(stream))
            .unwrap()
    });
    // A lying Content-Length on a body that is really over the SVG cap.
    server.route("/big.svg", |_| {
        let mut doc = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><desc>".to_vec();
        doc.extend(std::iter::repeat_n(b'x', MAX_SVG_BYTES));
        doc.extend_from_slice(b"</desc></svg>");
        Response::builder()
            .header(header::CONTENT_TYPE, "image/svg+xml")
            .body(Body::from(doc))
            .unwrap()
    });
    let fetcher = public_fetcher(&server);
    let base = format!("http://img.test:{}", server.addr.port());
    let r = fetch(&fetcher, &format!("{base}/big.png"), &[]).await;
    assert_eq!(category(&r), Some(ErrorCategory::TooLarge), "{r:?}");
    let r = fetch(&fetcher, &format!("{base}/big.svg"), &[]).await;
    assert_eq!(category(&r), Some(ErrorCategory::TooLarge), "{r:?}");
    // Just under the raster cap is fine for a PNG header.
    server.route("/fits.png", |_| {
        let mut bytes = png(16, 16);
        bytes.resize(MAX_BYTES, 0);
        Response::builder().body(Body::from(bytes)).unwrap()
    });
    assert!(
        fetch(&fetcher, &format!("{base}/fits.png"), &[])
            .await
            .is_ok()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pixel_bomb_header_over_the_cap_is_too_large_and_html_is_not_an_image() {
    let server = Server::start().await;
    server.image("/bomb.png", png(65535, 65535), "image/png");
    server.image("/wide.png", png(4096, 4097), "image/png");
    server.image("/max.png", png(4096, 4096), "image/png");
    server.image(
        "/page.png",
        b"<html><body><img src=x></body></html>".to_vec(),
        "image/png",
    );
    server.image("/empty.png", vec![], "image/png");
    server.image("/short.png", png(1, 1)[..20].to_vec(), "image/png");
    server.image("/bomb.svg", svg(5000, 5000, ""), "image/svg+xml");
    let fetcher = public_fetcher(&server);
    let base = format!("http://img.test:{}", server.addr.port());
    for (path, expected) in [
        ("/bomb.png", ErrorCategory::TooLarge),
        ("/wide.png", ErrorCategory::TooLarge),
        ("/bomb.svg", ErrorCategory::TooLarge),
        ("/page.png", ErrorCategory::NotAnImage),
        ("/empty.png", ErrorCategory::NotAnImage),
        ("/short.png", ErrorCategory::NotAnImage),
    ] {
        let r = fetch(&fetcher, &format!("{base}{path}"), &[]).await;
        assert_eq!(category(&r), Some(expected), "{path}: {r:?}");
    }
    let image = fetched(fetch(&fetcher, &format!("{base}/max.png"), &[]).await);
    assert_eq!((image.width, image.height), (4096, 4096));
}

#[tokio::test(flavor = "multi_thread")]
async fn avif_later_extent_cannot_bypass_the_pixel_cap() {
    let server = Server::start().await;
    server.image(
        "/multi.avif",
        super::sniff::fixtures::avif_extents(&[(1, 1), (8192, 8192)]),
        "image/avif",
    );
    let result = fetch(
        &public_fetcher(&server),
        &format!("http://img.test:{}/multi.avif", server.addr.port()),
        &[],
    )
    .await;
    assert_eq!(
        category(&result),
        Some(ErrorCategory::TooLarge),
        "{result:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn svg_with_script_handler_or_entity_bomb_is_unsafe() {
    let server = Server::start().await;
    server.image(
        "/script.svg",
        svg(10, 10, "<script>alert(1)</script>"),
        "image/svg+xml",
    );
    server.image(
        "/handler.svg",
        svg(10, 10, "<rect onload=\"alert(1)\"/>"),
        "image/svg+xml",
    );
    server.image(
        "/bomb.svg",
        b"<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;\">]><svg xmlns=\"http://www.w3.org/2000/svg\"><text>&b;</text></svg>".to_vec(),
        "image/svg+xml",
    );
    server.image(
        "/external.svg",
        svg(10, 10, "<image href=\"https://evil.example/track.png\"/>"),
        "image/svg+xml",
    );
    server.image(
        "/ok.svg",
        svg(10, 10, "<use href=\"#a\"/>"),
        "image/svg+xml",
    );
    let fetcher = public_fetcher(&server);
    let base = format!("http://img.test:{}", server.addr.port());
    for path in ["/script.svg", "/handler.svg", "/bomb.svg", "/external.svg"] {
        let r = fetch(&fetcher, &format!("{base}{path}"), &[]).await;
        assert_eq!(
            category(&r),
            Some(ErrorCategory::UnsafeSvg),
            "{path}: {r:?}"
        );
    }
    assert_eq!(
        fetched(fetch(&fetcher, &format!("{base}/ok.svg"), &[]).await).media_type,
        MediaType::Svg
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn redirects_to_loopback_link_local_and_unapproved_lan_never_connect() {
    let server = Server::start().await;
    let probe = Probe::v4().await;
    let lookup = MapLookup::with("img.test", vec![vec![LO]]);
    // The second listener is loopback too, but not the exempt address: the real class applies.
    lookup.set("lo.test", vec![vec![LO]]);
    lookup.set("ll.test", vec![vec!["169.254.169.254".parse().unwrap()]]);
    lookup.set("lan.test", vec![vec!["10.0.0.5".parse().unwrap()]]);
    lookup.set(
        "mixed.test",
        vec![vec![
            "169.254.1.1".parse().unwrap(),
            "10.0.0.5".parse().unwrap(),
        ]],
    );
    server.redirect(
        "/to-lo",
        &format!("http://lo.test:{}/x.png", probe.addr.port()),
    );
    server.redirect("/to-ll", "http://ll.test/x.png");
    server.redirect("/to-lan", "http://lan.test/x.png");
    server.redirect("/to-mixed", "http://mixed.test/x.png");
    server.redirect(
        "/to-localhost",
        &format!("http://localhost:{}/x.png", probe.addr.port()),
    );
    server.redirect(
        "/to-literal",
        &format!("http://127.0.0.1:{}/x.png", probe.addr.port()),
    );
    server.redirect("/to-ftp", "ftp://img.test/x.png");
    let fetcher = Fetcher::for_test(lookup, exempt(&server, AddressClass::Public));
    let base = format!("http://img.test:{}", server.addr.port());
    for (path, expected) in [
        ("/to-lo", ErrorCategory::BlockedAddress),
        ("/to-ll", ErrorCategory::BlockedAddress),
        ("/to-lan", ErrorCategory::LanNotApproved),
        ("/to-mixed", ErrorCategory::LanNotApproved),
        ("/to-localhost", ErrorCategory::BlockedAddress),
        ("/to-literal", ErrorCategory::BlockedAddress),
        ("/to-ftp", ErrorCategory::HttpStatus),
    ] {
        let r = fetch(&fetcher, &format!("{base}{path}"), &[]).await;
        assert_eq!(category(&r), Some(expected), "{path}: {r:?}");
        assert_eq!(
            r.unwrap_err().hops,
            if path == "/to-ftp" { 0 } else { 1 },
            "{path}"
        );
    }
    assert_eq!(
        probe.connections(),
        0,
        "the refused listener was never connected to"
    );
    assert_eq!(server.hits("/x.png").len(), 0);
}

#[test]
fn https_to_http_downgrade_and_foreign_schemes_are_refused_at_the_hop_rule() {
    use super::fetch::redirect_target;
    let https = url::Url::parse("https://img.test/a.png").unwrap();
    let http = url::Url::parse("http://img.test/a.png").unwrap();
    assert_eq!(
        redirect_target(&https, "http://img.test/b.png"),
        Err(ErrorCategory::BlockedAddress)
    );
    assert_eq!(
        redirect_target(&https, "//cdn.test/b.png").map(|u| u.to_string()),
        Ok("https://cdn.test/b.png".into())
    );
    assert_eq!(
        redirect_target(&http, "https://img.test/b.png").map(|u| u.to_string()),
        Ok("https://img.test/b.png".into())
    );
    assert_eq!(
        redirect_target(&http, "/b.png").map(|u| u.to_string()),
        Ok("http://img.test/b.png".into())
    );
    for bad in [
        "ftp://img.test/b.png",
        "file:///etc/passwd",
        "javascript:1",
        "data:text/plain,x",
    ] {
        assert_eq!(
            redirect_target(&http, bad),
            Err(ErrorCategory::HttpStatus),
            "{bad}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn six_redirects_are_refused_and_five_are_followed() {
    let server = Server::start().await;
    let base = format!("http://img.test:{}", server.addr.port());
    for i in 0..6 {
        server.redirect(&format!("/r{i}"), &format!("{base}/r{}", i + 1));
    }
    server.image("/r6", png(2, 2), "image/png");
    server.image("/r5-end", png(2, 2), "image/png");
    server.redirect("/five", &format!("{base}/f1"));
    server.redirect("/f1", &format!("{base}/f2"));
    server.redirect("/f2", &format!("{base}/f3"));
    server.redirect("/f3", &format!("{base}/f4"));
    server.redirect("/f4", &format!("{base}/r5-end"));
    let fetcher = public_fetcher(&server);
    let r = fetch(&fetcher, &format!("{base}/r0"), &[]).await;
    assert_eq!(
        r,
        Err(FetchError {
            category: ErrorCategory::HttpStatus,
            status: Some(302),
            hops: 6,
            approval_host: None,
        })
    );
    assert!(
        server.hits("/r6").is_empty(),
        "the sixth redirect was not followed"
    );
    let image = fetched(fetch(&fetcher, &format!("{base}/five"), &[]).await);
    assert_eq!(image.hops, 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn dns_rebinding_between_check_and_connect_never_reaches_loopback() {
    let server = Server::start().await;
    let port = server.addr.port();
    // The same host:port, resolved a second time, answers a different loopback address. Prefer
    // `[::1]:port` (truly the same port); without IPv6 fall back to another v4 port.
    let (probe, second): (Probe, IpAddr) =
        match Probe::bind((Ipv6Addr::LOCALHOST, port).into()).await {
            Some(probe) => (probe, IpAddr::V6(Ipv6Addr::LOCALHOST)),
            None => (Probe::v4().await, LO),
        };
    let redirect_port = probe.addr.port();
    let lookup = MapLookup::with("img.test", vec![vec![LO], vec![second]]);
    server.redirect("/a.png", &format!("http://img.test:{redirect_port}/b.png"));
    server.image("/b.png", png(1, 1), "image/png");
    let fetcher = Fetcher::for_test(lookup.clone(), exempt(&server, AddressClass::Public));
    let r = fetch(&fetcher, &format!("http://img.test:{port}/a.png"), &[]).await;
    assert_eq!(category(&r), Some(ErrorCategory::BlockedAddress), "{r:?}");
    assert_eq!(lookup.calls.load(Ordering::SeqCst), 2, "one lookup per hop");
    assert_eq!(
        probe.connections(),
        0,
        "the rebound address was never connected to"
    );
    assert!(server.hits("/b.png").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn ipv4_mapped_loopback_is_unmapped_and_refused() {
    let probe = Probe::v4().await;
    let lookup = MapLookup::with("img.test", vec![vec!["::ffff:127.0.0.1".parse().unwrap()]]);
    lookup.set("nat64.test", vec![vec!["64:ff9b::7f00:1".parse().unwrap()]]);
    lookup.set("compat.test", vec![vec!["::127.0.0.1".parse().unwrap()]]);
    lookup.set(
        "siit.test",
        vec![vec!["::ffff:0:127.0.0.1".parse().unwrap()]],
    );
    lookup.set(
        "six-to-four.test",
        vec![vec!["2002:7f00:1::1".parse().unwrap()]],
    );
    let fetcher = Fetcher::for_test(lookup, None);
    let mut mismatches = Vec::new();
    for host in [
        "img.test",
        "nat64.test",
        "compat.test",
        "siit.test",
        "six-to-four.test",
        "[::127.0.0.1]",
        "[::ffff:0:127.0.0.1]",
        "[2002:7f00:1::1]",
    ] {
        let r = fetch(
            &fetcher,
            &format!("http://{host}:{}/x.png", probe.addr.port()),
            &[],
        )
        .await;
        if category(&r) != Some(ErrorCategory::BlockedAddress) {
            mismatches.push(format!("{host}: {r:?}"));
        }
    }
    assert_eq!(probe.connections(), 0);
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn compatible_loopback_redirect_is_refused() {
    let server = Server::start().await;
    let probe = Probe::v4().await;
    server.redirect(
        "/compat",
        &format!("http://[::127.0.0.1]:{}/x.png", probe.addr.port()),
    );
    let result = fetch(
        &public_fetcher(&server),
        &format!("http://img.test:{}/compat", server.addr.port()),
        &[],
    )
    .await;
    assert_eq!(
        category(&result),
        Some(ErrorCategory::BlockedAddress),
        "{result:?}"
    );
    assert_eq!(result.unwrap_err().hops, 1);
    assert_eq!(probe.connections(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn lan_host_is_refused_until_approved_then_fetched() {
    let server = Server::start().await;
    server.image("/logo.png", png(8, 8), "image/png");
    let port = server.addr.port();
    // The test server stands in for a LAN host (its exact address is classed `Lan`).
    let fetcher = Fetcher::for_test(
        MapLookup::with("media.local", vec![vec![LO]]),
        exempt(&server, AddressClass::Lan),
    );
    let url = format!("http://media.local:{port}/logo.png");
    let r = fetch(&fetcher, &url, &[]).await;
    assert_eq!(category(&r), Some(ErrorCategory::LanNotApproved), "{r:?}");
    assert_eq!(server.total_hits(), 0, "nothing was connected to");
    // Approval is per exact host:port (§5.1).
    let r = fetch(&fetcher, &url, &["media.local:80"]).await;
    assert_eq!(category(&r), Some(ErrorCategory::LanNotApproved));
    let r = fetch(
        &fetcher,
        &url,
        &["other.local:80", &format!("MEDIA.LOCAL:{port}")],
    )
    .await;
    assert_eq!(server.total_hits(), 1);
    assert_eq!(fetched(r).media_type, MediaType::Png);
    // Approval never admits an always-refused class (§5.2): the same approved host:port
    // resolving to loopback or link-local stays blocked.
    let probe = Probe::v4().await;
    let lookup = MapLookup::with("media.local", vec![vec![LO]]);
    lookup.set("ll.local", vec![vec!["169.254.9.9".parse().unwrap()]]);
    let fetcher = Fetcher::for_test(lookup, None);
    let approved = [
        format!("media.local:{}", probe.addr.port()),
        "ll.local:80".to_owned(),
    ];
    let approved: Vec<&str> = approved.iter().map(String::as_str).collect();
    let r = fetch(
        &fetcher,
        &format!("http://media.local:{}/x.png", probe.addr.port()),
        &approved,
    )
    .await;
    assert_eq!(category(&r), Some(ErrorCategory::BlockedAddress));
    let r = fetch(&fetcher, "http://ll.local/x.png", &approved).await;
    assert_eq!(category(&r), Some(ErrorCategory::BlockedAddress));
    assert_eq!(probe.connections(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn literal_loopback_and_localhost_names_are_refused_before_any_request() {
    let probe = Probe::v4().await;
    let port = probe.addr.port();
    let lookup = MapLookup::with("localhost", vec![vec![LO]]);
    lookup.set("a.localhost", vec![vec![LO]]);
    let fetcher = Fetcher::for_test(lookup.clone(), None);
    for url in [
        format!("http://127.0.0.1:{port}/x.png"),
        format!("http://[::1]:{port}/x.png"),
        format!("http://0.0.0.0:{port}/x.png"),
        format!("http://169.254.169.254:{port}/x.png"),
        format!("http://localhost:{port}/x.png"),
        format!("http://a.localhost:{port}/x.png"),
        format!("http://LOCALHOST.:{port}/x.png"),
    ] {
        let r = fetch(&fetcher, &url, &[]).await;
        assert_eq!(
            category(&r),
            Some(ErrorCategory::BlockedAddress),
            "{url}: {r:?}"
        );
    }
    // A literal LAN address needs approval, like a name would.
    let r = fetch(&fetcher, "http://10.0.0.5/x.png", &[]).await;
    assert_eq!(category(&r), Some(ErrorCategory::LanNotApproved));
    assert_eq!(
        lookup.calls.load(Ordering::SeqCst),
        0,
        "no lookup for a refused name or literal"
    );
    assert_eq!(probe.connections(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn mixed_answers_drop_refused_addresses_and_keep_the_rest() {
    let server = Server::start().await;
    server.image("/logo.png", png(3, 3), "image/png");
    let lookup = MapLookup::with(
        "img.test",
        vec![vec![
            "169.254.1.1".parse().unwrap(),
            "10.0.0.5".parse().unwrap(),
            LO,
        ]],
    );
    let fetcher = Fetcher::for_test(lookup, exempt(&server, AddressClass::Public));
    let image = fetched(
        fetch(
            &fetcher,
            &format!("http://img.test:{}/logo.png", server.addr.port()),
            &[],
        )
        .await,
    );
    assert_eq!((image.width, image.height), (3, 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn no_cookie_or_referer_is_sent_and_the_user_agent_is_ours() {
    let server = Server::start().await;
    let base = format!("http://img.test:{}", server.addr.port());
    server.redirect("/a.png", &format!("{base}/b.png"));
    server.image("/b.png", png(1, 1), "image/png");
    let fetcher = public_fetcher(&server);
    let image = fetched(fetch(&fetcher, &format!("{base}/a.png"), &[]).await);
    assert_eq!(image.hops, 1);
    let second = &server.hits("/b.png")[0];
    assert!(second.get(header::COOKIE).is_none(), "{second:?}");
    assert!(second.get(header::REFERER).is_none(), "{second:?}");
    assert_eq!(
        second.get(header::USER_AGENT),
        Some(&HeaderValue::from_str(&format!("noPlayout/{}", env!("CARGO_PKG_VERSION"))).unwrap())
    );
    assert_eq!(
        fetcher.user_agent(),
        format!("noPlayout/{}", env!("CARGO_PKG_VERSION"))
    );
    // Fetch twice: still no cookie from the first exchange (no cookie store at all).
    fetched(fetch(&fetcher, &format!("{base}/a.png"), &[]).await);
    assert!(server.hits("/a.png")[1].get(header::COOKIE).is_none());
}

/// §4.7 log hygiene: a log line names `scheme://host[:port]/path`, never the userinfo, the
/// query string or the fragment.
#[test]
fn log_lines_name_scheme_host_port_and_path_only() {
    use super::{log_target, loggable};
    let url =
        url::Url::parse("https://user:secret@img.test:8443/logos/home.png?token=abc&x=1#frag")
            .unwrap();
    assert_eq!(log_target(&url), "https://img.test:8443/logos/home.png");
    assert_eq!(
        loggable("http://alice:pw@cdn.test/a.png?sig=zzz"),
        "http://cdn.test/a.png"
    );
    assert_eq!(loggable("https://img.test/a.png"), "https://img.test/a.png");
    assert_eq!(loggable("not a url"), "<not a link>");
    for text in [
        log_target(&url),
        loggable("http://alice:pw@cdn.test/a.png?sig=zzz"),
    ] {
        assert!(!text.contains("secret") && !text.contains("pw@"), "{text}");
        assert!(
            !text.contains("token") && !text.contains("sig=") && !text.contains('?'),
            "{text}"
        );
        assert!(!text.contains('#'), "{text}");
    }
}

/// §5.1: a `lanNotApproved` failure names the host:port to approve as typed in the URL, or in
/// the redirect hop that was refused, never a resolved address.
#[tokio::test(flavor = "multi_thread")]
async fn lan_refusals_name_the_host_to_approve_as_typed() {
    let server = Server::start().await;
    let lookup = MapLookup::with("img.test", vec![vec![LO]]);
    lookup.set("Lan.Test", vec![vec!["10.0.0.5".parse().unwrap()]]);
    lookup.set("lan.test", vec![vec!["10.0.0.5".parse().unwrap()]]);
    server.redirect("/to-lan", "http://Lan.Test:8080/x.png");
    let fetcher = Fetcher::for_test(lookup, exempt(&server, AddressClass::Public));
    let r = fetch(
        &fetcher,
        &format!("http://img.test:{}/to-lan", server.addr.port()),
        &[],
    )
    .await;
    let error = r.unwrap_err();
    assert_eq!(error.category, ErrorCategory::LanNotApproved);
    assert_eq!(
        error.approval_host.as_deref(),
        Some("lan.test:8080"),
        "the hop's host, lower-cased"
    );
    let r = fetch(&fetcher, "http://lan.test/x.png", &[]).await;
    assert_eq!(r.unwrap_err().approval_host.as_deref(), Some("lan.test:80"));
    let r = fetch(&fetcher, "http://10.0.0.5:9000/x.png", &[]).await;
    assert_eq!(
        r.unwrap_err().approval_host.as_deref(),
        Some("10.0.0.5:9000")
    );
    let r = fetch(&fetcher, "http://localhost/x.png", &[]).await;
    assert_eq!(
        r.unwrap_err().approval_host,
        None,
        "a blocked address has nothing to approve"
    );
}

// ---- real network (run with `-- --ignored`): the production fetcher, system resolver, no
// exemption. These need internet access and the public hosts' availability.

fn real_fetcher() -> Fetcher {
    Fetcher::new()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet: a public https PNG on upload.wikimedia.org"]
async fn real_network_public_https_png_fetches_with_type_and_size() {
    let image = fetched(
        fetch(
            &real_fetcher(),
            "https://upload.wikimedia.org/wikipedia/commons/c/ca/1x1.png",
            &[],
        )
        .await,
    );
    assert_eq!(
        (image.media_type, image.width, image.height),
        (MediaType::Png, 1, 1)
    );
    assert_eq!(
        super::sniff::sniff(&image.bytes),
        super::sniff::Sniff::Image(MediaType::Png)
    );
    println!(
        "real network: 1x1.png {} bytes, {} hops",
        image.bytes.len(),
        image.hops
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet: expired.badssl.com and self-signed.badssl.com"]
async fn real_network_bad_certificates_are_the_tls_category() {
    for host in ["expired.badssl.com", "self-signed.badssl.com"] {
        let r = fetch(&real_fetcher(), &format!("https://{host}/"), &[]).await;
        assert_eq!(category(&r), Some(ErrorCategory::Tls), "{host}: {r:?}");
        println!("real network: {host} -> {:?}", r.unwrap_err().category);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet: a public name that resolves to loopback (localtest.me)"]
async fn real_network_loopback_names_are_refused_by_the_production_resolver() {
    // `localhost` is refused by name before any lookup; `localtest.me` is a public name whose
    // A record is 127.0.0.1 (no network traffic follows the lookup: the resolver refuses it).
    for url in [
        "http://localhost/",
        "http://localtest.me/x.png",
        "http://lvh.me/x.png",
    ] {
        let r = fetch(&real_fetcher(), url, &[]).await;
        assert_eq!(
            category(&r),
            Some(ErrorCategory::BlockedAddress),
            "{url}: {r:?}"
        );
        println!("real network: {url} -> {:?}", r.unwrap_err().category);
    }
}
