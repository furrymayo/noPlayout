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
