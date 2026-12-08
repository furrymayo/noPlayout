//! Persistent credential rotation regressions from the U0-engine cross-vendor review.
use super::rig::*;
use crate::http::ApiState;
use std::net::Ipv4Addr;
use std::sync::Arc;

async fn persistent_state(h: &HttpRig) -> (Arc<ApiState>, Arc<crate::token::LaunchToken>) {
    let token = crate::token::LaunchToken::persistent(&h.rig.dir).unwrap();
    let state = Arc::new(ApiState {
        health: h.rig.health.clone(),
        token: token.clone(),
        hostbus: Some(h.rig.bus.clone()),
        data: Some(h.rig.dir.clone()),
        ..ApiState::default()
    });
    let _ = state.playout.set(h.rig.handle.clone());
    let _ = state.settings.set(h.settings.clone());
    (state, token)
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_rotations_accept_one_current_token_and_return_a_live_key() {
    let h = HttpRig::start().await;
    let (state, token) = persistent_state(&h).await;
    let socket = crate::http::bind(0).await.unwrap();
    let addr = (Ipv4Addr::LOCALHOST, socket.local_addr().unwrap().port()).into();
    let stop = Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::router_with_settings(state),
        stop.clone(),
    ));
    for _ in 0..5 {
        let old = token.current().unwrap();
        let hdr = [(crate::TOKEN_HEADER, old.as_str())];
        let (a, b) = tokio::join!(
            request(addr, "POST", "/api/v1/token/rotate", &hdr, None),
            request(addr, "POST", "/api/v1/token/rotate", &hdr, None)
        );
        let mut statuses = [a.status, b.status];
        statuses.sort();
        assert_eq!(statuses, [200, 401]);
        let (winner, refused) = if a.status == 200 { (a, b) } else { (b, a) };
        assert_eq!(
            refused.title(),
            crate::http::problem::wording::TOKEN_REQUIRED
        );
        let new = winner.body["token"].as_str().unwrap();
        assert!(
            token.matches(new),
            "the returned credential must be current"
        );
        let r = request(
            addr,
            "POST",
            "/api/v1/token/rotate",
            &[(crate::TOKEN_HEADER, new)],
            None,
        )
        .await;
        assert_eq!(
            r.status, 200,
            "the winner's credential works on the next request"
        );
    }
    stop.notify_one();
}

/// A disk failure during rotation is not an authentication failure.
#[cfg(unix)]
#[tokio::test]
async fn rotation_write_denied_is_500_and_keeps_the_current_credential() {
    use std::os::unix::fs::PermissionsExt;
    let h = HttpRig::start().await;
    let (state, token) = persistent_state(&h).await;
    let socket = crate::http::bind(0).await.unwrap();
    let addr = (Ipv4Addr::LOCALHOST, socket.local_addr().unwrap().port()).into();
    let stop = Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::router_with_settings(state),
        stop.clone(),
    ));
    let old = token.current().unwrap();
    let (_, generation) = token.admission();
    std::fs::set_permissions(&h.rig.dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let response = request(
        addr,
        "POST",
        "/api/v1/token/rotate",
        &[(crate::TOKEN_HEADER, &old)],
        None,
    )
    .await;
    std::fs::set_permissions(&h.rig.dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        response.status, 500,
        "disk permission failure is not TOKEN_REQUIRED"
    );
    assert!(token.matches(&old));
    assert!(crate::token::read(&h.rig.dir).unwrap() == old);
    assert!(
        !generation.has_changed().unwrap(),
        "failed rotation must not revoke sockets"
    );
    stop.notify_one();
}

/// Both socket surfaces revoke launch credentials; only events admit independent user keys.
#[tokio::test(flavor = "multi_thread")]
async fn rotation_closes_launch_sockets_with_policy_but_keeps_user_sockets_open() {
    use futures_util::{SinkExt, StreamExt};
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::Message;

    let h = HttpRig::start().await;
    let (mut state, token) = persistent_state(&h).await;
    let hub = crate::monitor::Hub::new();
    hub.add_channel("1");
    Arc::get_mut(&mut state).unwrap().monitor = Some(hub);
    let old = token.current().unwrap();
    let (mut gated, publisher) = crate::http::RebindableServer::with_token(token.clone());
    publisher.set_router(crate::http::router_with_settings(state));
    let port = crate::http::bind(0)
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let lease = gated
        .apply(server(
            port,
            crate::settings::Scope::Localhost,
            Some("user_token_000000"),
        ))
        .await
        .unwrap();
    gated.commit(lease);
    let mut launch_sockets = Vec::new();
    let mut user_sockets = Vec::new();
    for path in [
        "/ws/events",
        "/ws/monitor/1/program",
        "/ws/monitor/1/preview",
    ] {
        let (socket, _) =
            tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{path}?token={old}"))
                .await
                .unwrap();
        launch_sockets.push(socket);
        // Connect users after rotation too, so the RED phase proves revocation first even
        // on the old monitor implementation that only admitted the launch credential.
    }
    let new = token.rotate_from(&old).await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    for socket in &mut launch_sockets {
        tokio::time::timeout_at(deadline, async {
            loop {
                match socket.next().await {
                    Some(Ok(Message::Close(Some(close)))) => {
                        assert_eq!(u16::from(close.code), 1008);
                        break;
                    }
                    Some(Ok(_)) => {}
                    _ => panic!("expected a policy close"),
                }
            }
        })
        .await
        .expect("old launch socket closes within one second of rotation");
    }
    for path in [
        "/ws/events",
        "/ws/monitor/1/program",
        "/ws/monitor/1/preview",
    ] {
        assert!(
            tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{path}?token={old}"))
                .await
                .is_err()
        );
        let user = tokio_tungstenite::connect_async(format!(
            "ws://127.0.0.1:{port}{path}?token=user_token_000000"
        ))
        .await;
        if path == "/ws/events" {
            user_sockets.push(user.expect("user token opens events").0);
        } else {
            assert!(
                matches!(
                    user,
                    Err(tokio_tungstenite::tungstenite::Error::Http(response))
                        if response.status() == 403
                ),
                "a user token is not a monitor credential"
            );
        }
        assert!(
            tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}{path}?token={new}"))
                .await
                .is_ok()
        );
    }
    token.rotate_from(&new).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1100)).await;
    for socket in &mut user_sockets {
        socket
            .send(Message::Ping(vec![1, 2, 3].into()))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                match socket.next().await {
                    Some(Ok(Message::Pong(bytes))) => {
                        assert_eq!(bytes.as_ref(), &[1, 2, 3]);
                        break;
                    }
                    Some(Ok(Message::Text(_))) | Some(Ok(Message::Binary(_))) => {}
                    _ => panic!("user access credential must remain connected"),
                }
            }
        })
        .await
        .expect("user socket is still live after rotation");
    }
    gated.shutdown().await;
}
