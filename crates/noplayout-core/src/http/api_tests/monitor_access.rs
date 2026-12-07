//! Review probe D: even a gate-validated LAN user token is not a monitor credential.
use super::rig::*;
use crate::http::ApiState;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn lan_user_token_opens_events_but_never_the_monitor() {
    let h = HttpRig::start().await;
    let token = crate::token::LaunchToken::persistent(&h.rig.dir).unwrap();
    let hub = crate::monitor::Hub::new();
    hub.add_channel("1");
    let state = Arc::new(ApiState {
        health: h.rig.health.clone(),
        token: token.clone(),
        hostbus: Some(h.rig.bus.clone()),
        monitor: Some(hub),
        ..ApiState::default()
    });
    let _ = state.playout.set(h.rig.handle.clone());
    let (mut gated, publisher) = crate::http::RebindableServer::with_token(token);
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
            crate::settings::Scope::Anyone,
            Some("user_token_000000"),
        ))
        .await
        .unwrap();
    gated.commit(lease);
    // No packet is sent: UDP connect just discovers the host's routed, non-loopback address.
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    route.set_broadcast(true).unwrap();
    route.connect((Ipv4Addr::BROADCAST, 9)).unwrap();
    let peer = route.local_addr().unwrap().ip();
    assert!(!peer.is_loopback() && !peer.is_unspecified());
    let addr = SocketAddr::new(peer, port);
    let (events, response) =
        tokio_tungstenite::connect_async(format!("ws://{addr}/ws/events?token=user_token_000000"))
            .await
            .expect("control: the LAN user token is admitted by the gate");
    assert_eq!(response.status(), 101);
    drop(events);
    for source in ["program", "preview"] {
        let result = tokio_tungstenite::connect_async(format!(
            "ws://{addr}/ws/monitor/1/{source}?token=user_token_000000"
        ))
        .await;
        assert!(
            matches!(
                result,
                Err(tokio_tungstenite::tungstenite::Error::Http(response))
                    if response.status() == 403
            ),
            "LAN access credentials never authorize the monitor"
        );
    }
    gated.shutdown().await;
}
