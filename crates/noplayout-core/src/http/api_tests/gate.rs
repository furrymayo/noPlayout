//! The access gate on every new route (ADR 0115, ADR 0125): a LAN peer without the access token
//! is refused, with it admitted; the launch token admits from loopback only; `/ws/events` too.

use super::rig::*;
use crate::http::rebind::PACKAGED_APP_ORIGIN;
use axum::body::Body;
use axum::extract::Request;
use std::net::{IpAddr, Ipv4Addr};

#[test]
fn variable_add_is_gated_on_lan_and_admits_access_and_loopback_launch_tokens() {
    let config = server(8686, crate::settings::Scope::Lan, Some("user_token_000000"));
    let launch = Some("launch_token_111");
    let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    for (peer, token, expected) in [
        (lan, None, Some(401)),
        (lan, Some("user_token_000000"), None),
        (lo, Some("launch_token_111"), None),
        (lan, Some("launch_token_111"), Some(401)),
    ] {
        let mut req = Request::builder()
            .method("POST")
            .uri("/api/v1/variables/home-score/add");
        if let Some(token) = token {
            req = if token == "launch_token_111" {
                req.header("x-noplayout-token", token)
            } else {
                req.header("authorization", format!("Bearer {token}"))
            };
        }
        let req = req.body(Body::from(r#"{"by":2}"#)).unwrap();
        assert_eq!(
            crate::http::refuse(&config, launch, peer, &req).map(|p| p.status),
            expected
        );
    }
}

/// Every user-facing path the engine registers (from the generated document and the OGraf
/// table), with one method each.
fn user_paths() -> Vec<String> {
    let state = std::sync::Arc::new(crate::http::ApiState::default());
    let (_, doc) = crate::http::api_v1::router(state.clone())
        .merge(crate::http::events::router(state))
        .split_for_parts();
    let doc = crate::http::openapi::document(doc);
    let mut paths: Vec<String> = doc
        .paths
        .paths
        .keys()
        .filter(|p| !p.starts_with("/api/v1/internal/"))
        .cloned()
        .collect();
    paths.extend(
        crate::http::ograf::PATHS
            .iter()
            .map(|(_, p)| format!("/ograf/v1{p}")),
    );
    paths.push("/api/openapi.json".into());
    paths.push("/api/docs".into());
    assert!(paths.len() > 40, "{paths:?}");
    paths
}

fn get(uri: &str, headers: &[(&str, &str)]) -> Request {
    let mut b = Request::builder().uri(uri);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    b.body(Body::empty()).unwrap()
}

#[test]
fn every_user_route_is_gated_for_lan_peers_and_admits_tokens() {
    let config = server(8686, crate::settings::Scope::Lan, Some("user_token_000000"));
    let launch = Some("launch_token_111");
    let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let status =
        |peer, req: &Request| crate::http::refuse(&config, launch, peer, req).map(|p| p.status);
    for path in user_paths() {
        let concrete = path
            .replace("{n}", "1")
            .replace("{itemId}", "00000000-0000-7000-8000-000000000001")
            .replace("{showId}", "00000000-0000-7000-8000-000000000001")
            .replace("{graphicId}", "00000000-0000-7000-8000-000000000001")
            .replace("{rendererId}", "1")
            .replace("{customActionId}", "x")
            .replace("{actionId}", "x");
        assert_eq!(
            status(lan, &get(&concrete, &[])),
            Some(401),
            "{path} open to a LAN peer"
        );
        assert_eq!(
            status(lo, &get(&concrete, &[])),
            Some(401),
            "{path} open to loopback without a token"
        );
        assert_eq!(
            status(
                lan,
                &get(&concrete, &[("authorization", "Bearer user_token_000000")])
            ),
            None,
            "{path} refuses the access token"
        );
        assert_eq!(
            status(
                lan,
                &get(&format!("{concrete}?token=user_token_000000"), &[])
            ),
            None
        );
        assert_eq!(
            status(
                lo,
                &get(&concrete, &[(crate::TOKEN_HEADER, "launch_token_111")])
            ),
            None,
            "{path} refuses the launch token from loopback"
        );
        assert_eq!(
            status(
                lan,
                &get(&concrete, &[(crate::TOKEN_HEADER, "launch_token_111")])
            ),
            Some(401),
            "{path} admits the launch token from the LAN"
        );
    }
    // A public peer is refused by scope before any token is read.
    assert_eq!(
        status(
            IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
            &get("/ws/events?token=user_token_000000", &[])
        ),
        Some(403)
    );
}

/// The real gated listener on loopback: 401 problem without a token, admitted with the launch
/// token header, the user token as Bearer or `?token=`, for HTTP and the event socket.
#[tokio::test(flavor = "multi_thread")]
async fn gated_listener_on_loopback_needs_a_token_for_http_and_the_event_socket() {
    let h = HttpRig::start().await;
    let (mut gated, publisher) = crate::http::RebindableServer::with_token(
        crate::token::LaunchToken::fixed(Some("launch_token_111".into())),
    );
    publisher.set_router(crate::http::router_with_settings(h.state.clone()));
    let port = {
        let l = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        l.local_addr().unwrap().port()
    };
    let lease = gated
        .apply(server(
            port,
            crate::settings::Scope::Localhost,
            Some("user_token_000000"),
        ))
        .await
        .unwrap();
    gated.commit(lease);
    let addr: std::net::SocketAddr = (Ipv4Addr::LOCALHOST, port).into();
    let r = request(addr, "POST", "/api/v1/rundown/take", &[], None).await;
    // The gate's problem keeps ADR 0115's shape: a generic title, the message in `detail`.
    assert_eq!(r.status, 401, "{r:?}");
    assert_eq!(r.body["detail"], "Check your access token.");
    assert!(r.is_problem());
    let r = request(
        addr,
        "GET",
        "/api/v1/playout",
        &[(crate::TOKEN_HEADER, "launch_token_111")],
        None,
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    let r = request(
        addr,
        "GET",
        "/api/v1/playout",
        &[("authorization", "Bearer user_token_000000")],
        None,
    )
    .await;
    assert_eq!(r.status, 200);
    let r = request(
        addr,
        "GET",
        "/api/v1/playout?token=user_token_000000",
        &[],
        None,
    )
    .await;
    assert_eq!(r.status, 200);
    let r = request(addr, "GET", "/ograf/v1/renderers", &[], None).await;
    assert_eq!(r.status, 401);
    // The event socket: refused without a token, upgraded with `?token=` (browser WebSockets
    // cannot set headers).
    let Err(err) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws/events")).await
    else {
        panic!("refused without a token");
    };
    assert!(err.to_string().contains("401"), "{err}");
    let (mut ws, resp) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws/events?token=user_token_000000"
    ))
    .await
    .unwrap();
    assert_eq!(resp.status().as_u16(), 101);
    let (mut ws2, _) = tokio_tungstenite::connect_async(format!(
        "ws://127.0.0.1:{port}/ws/events?token=launch_token_111"
    ))
    .await
    .unwrap();
    use futures_util::StreamExt;
    assert!(ws.next().await.is_some());
    assert!(ws2.next().await.is_some());
    ws.close(None).await.unwrap();
    ws2.close(None).await.unwrap();
    gated.shutdown().await;
}

/// R-E findings 1 and 6 on real sockets: a cross-site POST is refused on the public listener
/// before the token is looked at; the engine's own origin passes; a GET with a foreign Host is
/// refused. On the private origin a renderer-page POST (its own origin, no launch token) is
/// refused, the same POST with the launch token passes, and the app relay (launch token, no
/// Origin) keeps working.
#[tokio::test(flavor = "multi_thread")]
async fn cross_origin_posts_are_refused_on_both_listeners_and_the_app_relay_works() {
    let h = HttpRig::start().await;
    let (mut gated, publisher) = crate::http::RebindableServer::with_token(
        crate::token::LaunchToken::fixed(Some("launch_token_111".into())),
    );
    publisher.set_router(crate::http::router_with_settings(h.state.clone()));
    let port = {
        let l = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        l.local_addr().unwrap().port()
    };
    let lease = gated
        .apply(server(
            port,
            crate::settings::Scope::Localhost,
            Some("user_token_000000"),
        ))
        .await
        .unwrap();
    gated.commit(lease);
    let addr: std::net::SocketAddr = (Ipv4Addr::LOCALHOST, port).into();
    let bearer = ("authorization", "Bearer user_token_000000");
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[bearer, ("origin", "https://evil.example")],
        None,
    )
    .await;
    assert_eq!(r.status, 403, "{r:?}");
    assert!(r.is_problem());
    assert_eq!(
        r.body["detail"],
        "This page isn't allowed to control noPlayout."
    );
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[bearer, ("sec-fetch-site", "cross-site")],
        None,
    )
    .await;
    assert_eq!(r.status, 403, "{r:?}");
    let own = format!("http://127.0.0.1:{port}");
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[bearer, ("origin", &own)],
        None,
    )
    .await;
    assert!(r.status != 403 && r.status != 401, "{r:?}");
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[bearer, ("origin", PACKAGED_APP_ORIGIN)],
        None,
    )
    .await;
    assert!(r.status != 403 && r.status != 401, "{r:?}");
    // Reads with a foreign Host (DNS rebinding) are refused; our own Host is fine.
    let head = "GET /api/v1/playout HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\nAuthorization: Bearer user_token_000000\r\n\r\n";
    let r = exchange(addr, head, &[]).await.unwrap();
    assert_eq!(r.status, 403, "{r:?}");
    let r = request(addr, "GET", "/api/v1/playout", &[bearer], None).await;
    assert_eq!(r.status, 200, "{r:?}");
    gated.shutdown().await;

    // The private origin: the renderer page's origin needs the launch token.
    let socket = crate::http::bind(0).await.unwrap();
    let private_port = socket.local_addr().unwrap().port();
    let policy = std::sync::Arc::new(std::sync::RwLock::new(server(
        8686,
        crate::settings::Scope::Anyone,
        None,
    )));
    let stop = std::sync::Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::private_router(h.state.clone(), policy, private_port),
        stop.clone(),
    ));
    let addr: std::net::SocketAddr = (Ipv4Addr::LOCALHOST, private_port).into();
    let renderer = format!("http://127.0.0.1:{private_port}");
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[("origin", &renderer)],
        None,
    )
    .await;
    assert_eq!(r.status, 403, "a graphic in CEF cannot take: {r:?}");
    assert!(r.is_problem());
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[
            ("origin", &renderer),
            (crate::TOKEN_HEADER, "launch_token_111"),
        ],
        None,
    )
    .await;
    assert!(r.status != 403 && r.status != 401, "{r:?}");
    let r = request(
        addr,
        "POST",
        "/api/v1/rundown/take",
        &[(crate::TOKEN_HEADER, "launch_token_111")],
        None,
    )
    .await;
    assert!(r.status != 403 && r.status != 401, "the app relay: {r:?}");
    // The renderer page itself reads its assets and the host protocol ungated.
    let r = request(
        addr,
        "GET",
        "/api/v1/playout",
        &[("origin", &renderer)],
        None,
    )
    .await;
    assert_eq!(r.status, 200, "{r:?}");
    stop.notify_one();
}

/// GAP-E10 (ADR 0136 §4): behind the gate, an app origin's preflight is a 204 with the methods
/// and headers the UI uses, before any token check; its real requests carry the echoed origin
/// and the exposed headers; a foreign origin gets no CORS header at all.
#[tokio::test(flavor = "multi_thread")]
async fn cors_answers_app_origins_only_and_preflights_before_the_token_check() {
    use axum::routing::{get, post};
    let policy = std::sync::Arc::new(std::sync::RwLock::new(server(
        8686,
        crate::settings::Scope::Lan,
        Some("user_token_000000"),
    )));
    let app = axum::Router::new()
        .route(
            "/api/v1/x",
            get(|| async { "x" }).post(|| async { "posted" }),
        )
        .route("/api/v1/y", post(|| async { "y" }));
    let app = crate::http::gated(
        app,
        policy,
        crate::token::LaunchToken::fixed(Some("launch_token_111".into())),
        51234,
        None,
    );
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = std::sync::Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(listener, app, stop.clone()));
    let tauri = ("origin", PACKAGED_APP_ORIGIN);
    // Preflight: no token, 204, the allow lists, the origin echoed.
    let r = request(
        addr,
        "OPTIONS",
        "/api/v1/x",
        &[
            tauri,
            ("access-control-request-method", "POST"),
            ("access-control-request-headers", "x-noplayout-token"),
        ],
        None,
    )
    .await;
    assert_eq!(r.status, 204, "{r:?}");
    assert_eq!(
        r.header("access-control-allow-origin").as_deref(),
        Some(PACKAGED_APP_ORIGIN)
    );
    assert_eq!(
        r.header("access-control-allow-methods").as_deref(),
        Some("GET, POST, PUT, PATCH, DELETE")
    );
    assert_eq!(
        r.header("access-control-allow-headers").as_deref(),
        Some("content-type, x-noplayout-token, if-match, authorization")
    );
    assert_eq!(r.header("vary").as_deref(), Some("origin"));
    // The real request still needs the token; the refusal is readable by the browser.
    let r = request(addr, "POST", "/api/v1/x", &[tauri], None).await;
    assert_eq!(r.status, 401, "{r:?}");
    assert_eq!(
        r.header("access-control-allow-origin").as_deref(),
        Some(PACKAGED_APP_ORIGIN)
    );
    let r = request(
        addr,
        "POST",
        "/api/v1/x",
        &[tauri, (crate::TOKEN_HEADER, "launch_token_111")],
        None,
    )
    .await;
    assert_eq!((r.status, r.raw.as_str()), (200, "posted"), "{r:?}");
    assert_eq!(
        r.header("access-control-allow-origin").as_deref(),
        Some(PACKAGED_APP_ORIGIN)
    );
    assert_eq!(
        r.header("access-control-expose-headers").as_deref(),
        Some("etag, retry-after")
    );
    for o in [
        "tauri://localhost",
        "tauri://localhost:9999",
        "http://tauri.localhost",
        "https://tauri.localhost",
        "http://tauri.localhost:43210",
    ]
    .into_iter()
    .filter(|o| *o != PACKAGED_APP_ORIGIN)
    {
        // Only the packaged origin itself (review t_5862947a R2): its other ports, scheme
        // aliases and the other platform's form get no CORS answer and no preflight.
        let r = request(
            addr,
            "GET",
            "/api/v1/x",
            &[("origin", o), (crate::TOKEN_HEADER, "launch_token_111")],
            None,
        )
        .await;
        assert!(
            r.header("access-control-allow-origin").is_none(),
            "{o} {r:?}"
        );
        let r = request(addr, "OPTIONS", "/api/v1/x", &[("origin", o)], None).await;
        assert_ne!(r.status, 204, "{o} {r:?}");
        assert!(
            r.header("access-control-allow-origin").is_none(),
            "{o} {r:?}"
        );
    }
    // A foreign origin: no CORS header on the answer and no preflight (the gate's own 401).
    let evil = ("origin", "https://evil.example");
    let r = request(addr, "OPTIONS", "/api/v1/x", &[evil], None).await;
    assert_ne!(r.status, 204, "{r:?}");
    assert!(r.header("access-control-allow-origin").is_none(), "{r:?}");
    let r = request(
        addr,
        "GET",
        "/api/v1/x",
        &[evil, (crate::TOKEN_HEADER, "launch_token_111")],
        None,
    )
    .await;
    assert_eq!(r.status, 200);
    assert!(r.header("access-control-allow-origin").is_none(), "{r:?}");
    // No Origin at all (curl, Companion): no CORS headers either.
    let r = request(
        addr,
        "GET",
        "/api/v1/x",
        &[(crate::TOKEN_HEADER, "launch_token_111")],
        None,
    )
    .await;
    assert_eq!(r.status, 200);
    assert!(r.header("access-control-allow-origin").is_none());
    stop.notify_one();
}
