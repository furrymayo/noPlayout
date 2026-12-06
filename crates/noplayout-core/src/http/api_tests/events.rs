//! `/ws/events` (ADR 0125 §5): snapshot-first unless `since` is current, tally frames with Take
//! IDs for Companion, settings and health frames, the launch token from loopback.

use super::rig::*;
use crate::playout::tests::rig::hash;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(h: &HttpRig, query: &str) -> Socket {
    let url = format!("ws://127.0.0.1:{}/ws/events{query}", h.port);
    let (socket, response) = tokio_tungstenite::connect_async(url).await.unwrap();
    assert_eq!(response.status().as_u16(), 101);
    socket
}

async fn next_frame(socket: &mut Socket) -> Value {
    loop {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
            .await
            .expect("a frame within 5 s")
            .expect("socket open")
            .unwrap();
        match msg {
            Message::Text(t) => return serde_json::from_str(&t).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// Read frames until one of `kind` arrives (skipping others), bounded.
async fn frame_of(socket: &mut Socket, kind: &str) -> Value {
    for _ in 0..50 {
        let f = next_frame(socket).await;
        if f["kind"] == kind {
            return f;
        }
    }
    panic!("no {kind} frame");
}

#[tokio::test(flavor = "multi_thread")]
async fn connect_gets_snapshot_health_and_settings_then_live_tally_with_take_ids() {
    let h = HttpRig::start().await;
    let s = h
        .rig
        .add("Scorebug", &hash('a'), "1", 1, json!({"homeScore": 0}))
        .await;
    let n = h.rig.take_id(s).await;
    let mut ws = connect(&h, "").await;
    let snapshot = next_frame(&mut ws).await;
    assert_eq!(snapshot["kind"], "snapshot");
    let rev = snapshot["rev"].as_u64().unwrap();
    assert_eq!(snapshot["payload"]["rev"], rev);
    assert!(snapshot["payload"]["show"]["name"].is_string());
    // Tally lists items on air or cued only; nothing is yet.
    assert_eq!(snapshot["payload"]["tally"], json!([]));
    let health = next_frame(&mut ws).await;
    assert_eq!(
        (health["kind"].as_str(), health["rev"].as_u64()),
        (Some("health"), Some(rev))
    );
    assert_eq!(health["payload"]["listener"]["state"], "listening");
    let settings = next_frame(&mut ws).await;
    assert_eq!(settings["kind"], "settings");
    assert_eq!(settings["payload"]["rev"], h.settings.snapshot().rev);
    assert_eq!(settings["payload"]["status"]["loadedFrom"], "defaults");

    // A take: a tally frame says the item is on air on channel 1, layer 1 (red for Companion).
    let r = h.post(&format!("/api/v1/takeid/{n}/take"), None).await;
    assert_eq!(r.status, 200);
    let tally = frame_of(&mut ws, "tally").await;
    assert!(tally["rev"].as_u64().unwrap() > rev);
    let item = &tally["payload"]["items"][0];
    assert_eq!(item["takeId"], n);
    assert_eq!(item["itemId"], s.to_string());
    assert_eq!(item["onAir"], json!([{"channel": "1", "layer": 1}]));
    assert_eq!(item["cued"], json!([]));

    // A committed settings change arrives as a settings frame.
    let snap = h.settings.snapshot();
    let mut doc = serde_json::to_value(&snap.document).unwrap();
    doc["ui"]["clock24h"] = json!(false);
    h.settings.put(snap.rev, doc, false).await.unwrap();
    let frame = frame_of(&mut ws, "settings").await;
    assert_eq!(frame["payload"]["rev"], h.settings.snapshot().rev);
    assert_ne!(frame["payload"]["rev"], snap.rev);

    // A health change arrives within the 1 Hz tick; an unchanged health sends nothing.
    h.listener
        .send(crate::http::ListenerStatus::Failed {
            port: 8686,
            scope: crate::settings::Scope::Anyone,
            reason: "Port 8686 is already used by another program.".into(),
            suggested_port: Some(8687),
        })
        .unwrap();
    let frame = frame_of(&mut ws, "health").await;
    assert_eq!(frame["payload"]["listener"]["state"], "failed");
    ws.close(None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn since_current_skips_the_snapshot_and_a_stale_since_gets_one() {
    let h = HttpRig::start().await;
    h.rig.add("Scorebug", &hash('a'), "1", 1, json!({})).await;
    let rev = h.rig.handle.snapshot().await.unwrap().rev;
    let mut ws = connect(&h, &format!("?since={rev}")).await;
    let first = next_frame(&mut ws).await;
    assert_eq!(
        first["kind"], "health",
        "no snapshot when the client is current"
    );
    let mut stale = connect(&h, "?since=1").await;
    let first = next_frame(&mut stale).await;
    assert_eq!(first["kind"], "snapshot");
    assert_eq!(first["rev"], rev);
    // Events after the snapshot carry higher revisions only; nothing at or below it repeats.
    h.rig.add("Matchup", &hash('b'), "1", 2, json!({})).await;
    let f = frame_of(&mut stale, "show").await;
    assert!(f["rev"].as_u64().unwrap() > rev);
    let f = frame_of(&mut ws, "show").await;
    assert!(f["rev"].as_u64().unwrap() > rev);
}

#[tokio::test(flavor = "multi_thread")]
async fn events_socket_needs_the_playout_service() {
    let state = std::sync::Arc::new(crate::http::ApiState::default());
    let socket = crate::http::bind(0).await.unwrap();
    let addr = socket.local_addr().unwrap();
    let stop = std::sync::Arc::new(tokio::sync::Notify::new());
    tokio::spawn(crate::http::serve_router(
        socket,
        crate::http::router_with_settings(state),
        stop.clone(),
    ));
    let Err(err) =
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{}/ws/events", addr.port())).await
    else {
        panic!("refused while starting");
    };
    assert!(err.to_string().contains("503"), "{err}");
    stop.notify_one();
}
