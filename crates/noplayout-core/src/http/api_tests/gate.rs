//! The access gate on every new route (ADR 0115, ADR 0125): a LAN peer without the access token
//! is refused, with it admitted; the launch token admits from loopback only; `/ws/events` too.

use super::rig::*;
use axum::body::Body;
use axum::extract::Request;
use std::net::{IpAddr, Ipv4Addr};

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
    let (mut gated, publisher) =
        crate::http::RebindableServer::with_ui_token(Some("launch_token_111".into()));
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
