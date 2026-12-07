//! M2 output routes at the engine level: the test pattern (route → health state → the host-bus
//! actions the program page receives) and NDI "Check again" (route → supervisor request).

use futures_util::{SinkExt, StreamExt};
use noplayout_core::client;
use noplayout_core::health::HealthState;
use noplayout_core::hostbus::HostBus;
use noplayout_core::http::{self, ApiState};
use noplayout_core::outputs::{ChannelOutputs, Request, output_config};
use noplayout_core::testpattern;
use noplayout_core::time::TimeSource;
use noplayout_proto::Format;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio_tungstenite::tungstenite::Message;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const TOKEN: &str = "ui-token";

struct Engine {
    port: u16,
    health: HealthState,
    bus: HostBus,
    outputs_rx: mpsc::UnboundedReceiver<Request>,
    stop: Arc<Notify>,
}

async fn engine() -> Engine {
    let bus = HostBus::start(&["1"], TimeSource::new(), None, None);
    let health = HealthState::new();
    health.add_channel(ChannelOutputs::new(
        "1",
        Format::HD1080P5994,
        output_config("1", |_| None),
    ));
    let (outputs, outputs_rx) = mpsc::unbounded_channel();
    let listener = http::bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        health: health.clone(),
        library: None,
        token: noplayout_core::token::LaunchToken::fixed(Some(TOKEN.into())),
        shutdown: stop.clone(),
        hostbus: Some(bus.clone()),
        host_dir: None,
        faults: None,
        monitor: None,
        outputs: Some(outputs),
        ..ApiState::default()
    });
    tokio::spawn(http::serve(listener, state, stop.clone()));
    Engine {
        port,
        health,
        bus,
        outputs_rx,
        stop,
    }
}

fn post(
    port: u16,
    token: &str,
    path: &str,
    body: Value,
) -> tokio::task::JoinHandle<Result<Value, client::ClientError>> {
    let path = path.to_owned();
    let token = token.to_owned();
    tokio::task::spawn_blocking(move || {
        client::post_json(port, &token, &path, &body, Duration::from_secs(10))
            .map(|b| serde_json::from_str(&b).unwrap())
    })
}

async fn program_page(port: u16, bus: &HostBus) -> Ws {
    let ch = bus.channel("1").unwrap();
    let inc = ch.new_incarnation("launch-token".into()).await.unwrap();
    ch.promote(inc).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/ws/host/1"))
        .await
        .unwrap();
    ws.send(Message::Text(
        json!({"type": "Register", "channel": "1", "role": "program", "hostVersion": "0.0.1",
               "inc": inc, "token": "launch-token"})
        .to_string()
        .into(),
    ))
    .await
    .unwrap();
    let snap = next_json(&mut ws).await;
    assert_eq!(snap["type"], "Snapshot");
    ws
}

async fn next_json(ws: &mut Ws) -> Value {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("message within 5 s")
            .unwrap()
            .unwrap();
        if let Message::Text(t) = m {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if v["type"] != "TimeSync" {
                return v;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_pattern_route_drives_the_reserved_layer_and_health() {
    let e = engine().await;
    let mut page = program_page(e.port, &e.bus).await;
    assert!(!e.health.snapshot().channels[0].test_pattern);

    // On: the page gets `load` on layer 999 with the embedded package, then `playAction`.
    let r = post(
        e.port,
        TOKEN,
        "/api/v1/outputs/test-pattern",
        json!({"on": true}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(r, json!({"on": true, "channel": "1"}));
    let load = next_json(&mut page).await;
    assert_eq!(load["type"], "Action");
    assert_eq!(load["method"], "load");
    assert_eq!(load["params"]["layer"], testpattern::LAYER);
    assert_eq!(load["params"]["graphicUrl"], testpattern::manifest_url());
    assert_eq!(load["params"]["data"]["channelName"], "Main");
    assert_eq!(load["params"]["cued"], false);
    let play = next_json(&mut page).await;
    assert_eq!(play["method"], "playAction");
    assert_eq!(play["instanceId"], load["instanceId"]);
    assert!(e.health.snapshot().channels[0].test_pattern);
    let view = e.bus.channel("1").unwrap().inspect().await.unwrap();
    assert_eq!(view.instances.len(), 1);
    assert_eq!(view.instances[0].layer, testpattern::LAYER);

    // On again: idempotent, nothing dispatched.
    let r = post(
        e.port,
        TOKEN,
        "/api/v1/outputs/test-pattern",
        json!({"on": true}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(r["on"], true);
    assert_eq!(
        e.bus
            .channel("1")
            .unwrap()
            .inspect()
            .await
            .unwrap()
            .last_seq,
        2
    );

    // Off: `dispose` of the same instance; the layer is empty again.
    let r = post(
        e.port,
        TOKEN,
        "/api/v1/outputs/test-pattern",
        json!({"on": false}),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(r["on"], false);
    let dispose = next_json(&mut page).await;
    assert_eq!(dispose["method"], "dispose");
    assert_eq!(dispose["instanceId"], load["instanceId"]);
    assert!(!e.health.snapshot().channels[0].test_pattern);
    assert!(
        e.bus
            .channel("1")
            .unwrap()
            .inspect()
            .await
            .unwrap()
            .instances
            .is_empty()
    );

    // Gated like the other UI routes; unknown channel is 404; bad body is 4xx.
    let r = post(
        e.port,
        "wrong",
        "/api/v1/outputs/test-pattern",
        json!({"on": true}),
    )
    .await
    .unwrap();
    assert!(
        matches!(r, Err(client::ClientError::Status(403, _))),
        "{r:?}"
    );
    let r = post(
        e.port,
        TOKEN,
        "/api/v1/outputs/test-pattern",
        json!({"on": true, "channel": "9"}),
    )
    .await
    .unwrap();
    assert!(
        matches!(r, Err(client::ClientError::Status(404, _))),
        "{r:?}"
    );
    let r = post(
        e.port,
        TOKEN,
        "/api/v1/outputs/test-pattern",
        json!({"off": 1}),
    )
    .await
    .unwrap();
    assert!(
        matches!(r, Err(client::ClientError::Status(422 | 400, _))),
        "{r:?}"
    );
    e.stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn ndi_check_route_reaches_the_supervisor() {
    let mut e = engine().await;
    let waiter = post(e.port, TOKEN, "/api/v1/outputs/ndi/check", json!({}));
    let req = tokio::time::timeout(Duration::from_secs(5), e.outputs_rx.recv())
        .await
        .unwrap()
        .unwrap();
    match req {
        Request::NdiCheckAgain { channel, reply } => {
            assert_eq!(channel, "1");
            reply.send(Ok(())).unwrap();
        }
    }
    let r = waiter.await.unwrap().unwrap();
    assert_eq!(r["accepted"], true);
    // No output process: 503 with the supervisor's reason.
    let waiter = post(e.port, TOKEN, "/api/v1/outputs/ndi/check", json!({}));
    let Request::NdiCheckAgain { reply, .. } = e.outputs_rx.recv().await.unwrap();
    reply.send(Err("no output process".into())).unwrap();
    let r = waiter.await.unwrap();
    assert!(
        matches!(&r, Err(client::ClientError::Status(503, b)) if b.contains("no output process")),
        "{r:?}"
    );
    // Token gate.
    let r = post(e.port, "wrong", "/api/v1/outputs/ndi/check", json!({}))
        .await
        .unwrap();
    assert!(matches!(r, Err(client::ClientError::Status(403, _))));
    e.stop.notify_one();
}
