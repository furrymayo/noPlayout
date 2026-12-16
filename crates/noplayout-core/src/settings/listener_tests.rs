use super::api_tests::{request, request_at};
use super::*;
use axum::{Json, Router, routing::get};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
fn app() -> Router {
    Router::new().route(
        "/probe",
        get(|| async { Json(serde_json::json!({"ok":true})) }),
    )
}
/// A port for `scope` held from port 0 until the server's bind takes it over
/// (`crate::test_ports`), so no parallel test can take it in between.
fn reserved(scope: Scope) -> u16 {
    crate::test_ports::reserve_http(scope)
}
fn address(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}
#[tokio::test]
async fn real_listener_holds_old_until_commit_plus_two_seconds_and_undo_closes_new() {
    let (mut server, publisher) = crate::http::RebindableServer::new();
    publisher.set_router(app());
    let old = Server {
        port: reserved(Scope::Localhost),
        scope: Scope::Localhost,
        access_token: None,
    };
    let lease = server.apply(old.clone()).await.unwrap();
    server.commit(lease);
    let new = Server {
        port: reserved(Scope::Localhost),
        ..old.clone()
    };
    let lease = server.apply(new.clone()).await.unwrap();
    for p in [old.port, new.port] {
        assert_eq!(request_at(address(p), "GET", "/probe", "", "").await.0, 200);
    }
    server.undo(lease).await.unwrap();
    assert!(
        tokio::net::TcpStream::connect(address(new.port))
            .await
            .is_err()
    );
    assert_eq!(
        request_at(address(old.port), "GET", "/probe", "", "")
            .await
            .0,
        200
    );
    // The undo released `new`; the committed move goes to a freshly reserved port rather
    // than re-binding the released one (a parallel test may hold it by now).
    let new = Server {
        port: reserved(Scope::Localhost),
        ..old.clone()
    };
    let lease = server.apply(new.clone()).await.unwrap();
    server.commit(lease);
    assert_eq!(
        request_at(address(old.port), "GET", "/probe", "", "")
            .await
            .0,
        200
    );
    tokio::time::sleep(std::time::Duration::from_millis(2150)).await;
    assert!(
        tokio::net::TcpStream::connect(address(old.port))
            .await
            .is_err()
    );
    assert_eq!(
        request_at(address(new.port), "GET", "/probe", "", "")
            .await
            .0,
        200
    );
    server.shutdown().await;
}
#[tokio::test]
async fn same_port_policy_change_is_reversible_and_localhost_has_both_families() {
    let (mut server, publisher) = crate::http::RebindableServer::new();
    publisher.set_router(app());
    let old = Server {
        port: reserved(Scope::Anyone),
        scope: Scope::Anyone,
        access_token: None,
    };
    let lease = server.apply(old.clone()).await.unwrap();
    server.commit(lease);
    let new = Server {
        scope: Scope::Localhost,
        access_token: Some("test_only_token_123".into()),
        ..old.clone()
    };
    let lease = server.apply(new.clone()).await.unwrap();
    assert_eq!(
        request_at(address(old.port), "GET", "/probe", "", "")
            .await
            .0,
        401
    );
    assert_eq!(
        request_at(
            address(old.port),
            "GET",
            "/probe",
            "Authorization: Bearer test_only_token_123\r\n",
            ""
        )
        .await
        .0,
        200
    );
    let v6 = SocketAddr::new(IpAddr::V6(std::net::Ipv6Addr::LOCALHOST), old.port);
    assert_eq!(
        request_at(v6, "GET", "/probe?token=test_only_token_123", "", "")
            .await
            .0,
        200
    );
    server.undo(lease).await.unwrap();
    assert_eq!(
        request_at(address(old.port), "GET", "/probe", "", "")
            .await
            .0,
        200
    );
    server.shutdown().await;
}
#[test]
fn lan_gate_accepts_private_loopback_link_local_not_public_or_unspecified() {
    for s in [
        "10.0.0.1",
        "172.16.1.1",
        "192.168.1.1",
        "127.0.0.1",
        "169.254.1.1",
        "::1",
        "fc00::1",
        "fdff::1",
        "fe80::1",
        "::ffff:192.168.1.1",
    ] {
        assert!(Scope::Lan.allows(s.parse().unwrap()), "{s}");
    }
    for s in [
        "8.8.8.8",
        "172.15.0.1",
        "0.0.0.0",
        "::",
        "2001:4860::1",
        "ff02::1",
        "::ffff:8.8.8.8",
    ] {
        assert!(!Scope::Lan.allows(s.parse().unwrap()), "{s}");
    }
    assert!(!Scope::Localhost.allows("10.0.0.1".parse().unwrap()));
}
/// R1-3 plus ADR 0136: a launch token from loopback satisfies the gate for the app
/// and monitor; a gate-validated user access credential may also open the monitor.
/// Internal control routes retain their separate launch-token check.
#[tokio::test]
async fn launch_token_from_loopback_satisfies_the_access_token_gate_for_app_and_monitor_ws() {
    let (mut server, publisher) = crate::http::RebindableServer::with_token(
        crate::token::LaunchToken::fixed(Some("launch-only".into())),
    );
    let config = Server {
        port: reserved(Scope::Localhost),
        scope: Scope::Localhost,
        access_token: Some("test_only_token_123".into()),
    };
    let monitor = crate::monitor::Hub::new();
    monitor.add_channel("1");
    let state = std::sync::Arc::new(crate::http::ApiState {
        health: crate::health::HealthState::new(),
        library: None,
        token: crate::token::LaunchToken::fixed(Some("launch-only".into())),
        shutdown: std::sync::Arc::new(tokio::sync::Notify::new()),
        hostbus: None,
        host_dir: None,
        faults: None,
        monitor: Some(monitor),
        outputs: None,
        ..crate::http::ApiState::default()
    });
    publisher.set_router(crate::http::router(state));
    let lease = server.apply(config.clone()).await.unwrap();
    server.commit(lease);
    let addr = address(config.port);
    // The app reaches a user route with the launch token header (no access token known).
    assert_eq!(
        request_at(addr, "GET", "/api/v1/health", "", "").await.0,
        401
    );
    assert_eq!(
        request_at(
            addr,
            "GET",
            "/api/v1/health",
            "x-noplayout-token: launch-only\r\n",
            ""
        )
        .await
        .0,
        200
    );
    let ws = |token: &str| {
        let url = format!("ws://{addr}/ws/monitor/1/program?token={token}");
        async move {
            match tokio_tungstenite::connect_async(url).await {
                Ok((socket, response)) => {
                    drop(socket);
                    response.status().as_u16()
                }
                Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
                    response.status().as_u16()
                }
                Err(e) => panic!("{e}"),
            }
        }
    };
    assert_eq!(
        ws("launch-only").await,
        101,
        "monitor WS with the launch token"
    );
    assert_eq!(
        ws("test_only_token_123").await,
        403,
        "the monitor route keeps its own launch-token check"
    );
    assert_eq!(ws("wrong").await, 401);
    server.shutdown().await;
}

#[tokio::test]
async fn optional_access_token_covers_user_routes_but_does_not_replace_internal_launch_token() {
    let (mut server, publisher) = crate::http::RebindableServer::new();
    let config = Server {
        port: reserved(Scope::Localhost),
        scope: Scope::Localhost,
        access_token: Some("test_only_token_123".into()),
    };
    // Real internal router: user access token is NEVER authority to shut down the engine.
    let state = std::sync::Arc::new(crate::http::ApiState {
        health: crate::health::HealthState::new(),
        library: None,
        token: crate::token::LaunchToken::fixed(Some("launch-only".into())),
        shutdown: std::sync::Arc::new(tokio::sync::Notify::new()),
        hostbus: None,
        host_dir: None,
        faults: None,
        monitor: None,
        outputs: None,
        ..crate::http::ApiState::default()
    });
    publisher.set_router(crate::http::router(state));
    let lease = server.apply(config.clone()).await.unwrap();
    server.commit(lease);
    let addr = address(config.port);
    assert_eq!(
        request_at(addr, "GET", "/api/v1/health", "", "").await.0,
        401
    );
    assert_eq!(
        request_at(
            addr,
            "GET",
            "/api/v1/health?token=test_only_token_123",
            "",
            ""
        )
        .await
        .0,
        200
    );
    assert_eq!(
        request_at(
            addr,
            "POST",
            "/api/v1/internal/shutdown",
            "Authorization: Bearer test_only_token_123\r\n",
            ""
        )
        .await
        .0,
        403
    );
    assert_eq!(
        request_at(
            addr,
            "POST",
            "/api/v1/internal/shutdown",
            "x-noplayout-token: launch-only\r\n",
            ""
        )
        .await
        .0,
        202
    );
    server.shutdown().await;
    let _ = request(app(), "GET", "/probe", "", "").await;
}
