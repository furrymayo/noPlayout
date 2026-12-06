//! Monitor relay end to end (M2-D6): a fake output process on the monitor socket → the engine →
//! a WebSocket client; credits returned per frame; a slow client never stalls the child
//! (frames are replaced, not queued); no-signal after 1 s; loopback + UI token.

use futures_util::{SinkExt, StreamExt};
use interprocess::local_socket::tokio::{Stream, prelude::*};
use noplayout_core::health::HealthState;
use noplayout_core::http::{self, ApiState};
use noplayout_core::monitor::{Hub, NEXT, NO_SIGNAL, Tap};
use noplayout_proto::{self as proto, MonitorDown, MonitorFrame, MonitorSource, MonitorUp};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const TOKEN: &str = "ui-token";

async fn server(hub: Hub) -> (u16, Arc<Notify>) {
    let listener = http::bind(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(Notify::new());
    let state = Arc::new(ApiState {
        health: HealthState::new(),
        library: None,
        ui_token: Some(TOKEN.into()),
        shutdown: stop.clone(),
        hostbus: None,
        host_dir: None,
        faults: None,
        monitor: Some(hub),
        outputs: None,
        ..ApiState::default()
    });
    tokio::spawn(http::serve(listener, state, stop.clone()));
    (port, stop)
}

/// The fake output process's end of the monitor socket.
struct Child {
    stream: Stream,
}

impl Child {
    async fn connect(tap: &Tap, token: &str, source: MonitorSource) -> Self {
        let name = proto::socket_name(&tap.socket).unwrap();
        let stream = Stream::connect(name).await.unwrap();
        let child = Child { stream };
        child
            .send(&MonitorUp::Hello {
                proto: proto::PROTO_VERSION,
                token: token.into(),
                source,
            })
            .await;
        child
    }

    async fn send(&self, msg: &MonitorUp) {
        let mut tx = &self.stream;
        tx.write_all(&proto::encode_frame(msg).unwrap())
            .await
            .unwrap();
        tx.flush().await.unwrap();
    }

    async fn frame(&self, k: u64) {
        self.send(&MonitorUp::Frame(MonitorFrame {
            k,
            width: 480,
            height: 270,
            jpeg: jpeg(k),
        }))
        .await;
    }

    /// Read one credit (the engine returns exactly one per frame).
    async fn credit(&self) -> Option<MonitorDown> {
        let mut rx = &self.stream;
        let mut prefix = [0u8; 4];
        let read = async {
            rx.read_exact(&mut prefix).await.ok()?;
            let len = proto::frame_len(prefix).ok()?;
            let mut body = vec![0u8; len];
            rx.read_exact(&mut body).await.ok()?;
            proto::decode_body::<MonitorDown>(&body).ok()
        };
        tokio::time::timeout(Duration::from_secs(5), read)
            .await
            .ok()
            .flatten()
    }
}

fn jpeg(k: u64) -> Vec<u8> {
    let mut v = vec![0xff, 0xd8];
    v.extend_from_slice(&k.to_le_bytes());
    v.extend_from_slice(&[0xff, 0xd9]);
    v
}

async fn ws(port: u16, path: &str, header_token: Option<&str>) -> Result<Ws, u16> {
    let mut req = format!("ws://127.0.0.1:{port}{path}")
        .into_client_request()
        .unwrap();
    if let Some(t) = header_token {
        req.headers_mut()
            .insert(noplayout_core::TOKEN_HEADER, t.parse().unwrap());
    }
    match tokio_tungstenite::connect_async(req).await {
        Ok((ws, _)) => Ok(ws),
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => Err(r.status().as_u16()),
        Err(e) => panic!("{e}"),
    }
}

async fn next(ws: &mut Ws, within: Duration) -> Option<Message> {
    tokio::time::timeout(within, ws.next())
        .await
        .ok()
        .flatten()
        .map(|m| m.unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_reach_the_client_and_credits_come_back() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("launch-token".into());
    let (port, stop) = server(hub).await;
    let child = Child::connect(&tap, "launch-token", MonitorSource::Program).await;
    let mut client = ws(port, "/ws/monitor/1/program", Some(TOKEN))
        .await
        .unwrap();

    child.frame(1).await;
    assert_eq!(child.credit().await, Some(MonitorDown::Credit { n: 1 }));
    let got = next(&mut client, Duration::from_secs(5)).await.unwrap();
    assert_eq!(got, Message::Binary(jpeg(1).into()));

    // One in flight: a second frame waits for "next".
    child.frame(2).await;
    assert_eq!(child.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut client, Duration::from_millis(300)).await,
        None,
        "nothing before the client asks"
    );
    client.send(Message::Text(NEXT.into())).await.unwrap();
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(2).into())
    );
    stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_channel_closes_a_monitor_client_that_never_returns_its_credit() {
    let hub = Hub::new();
    let tap = hub.listen("2").unwrap();
    tap.expect_token("launch-token".into());
    let (port, stop) = server(hub.clone()).await;
    let child = Child::connect(&tap, "launch-token", MonitorSource::Program).await;
    let mut client = ws(port, "/ws/monitor/2/program", Some(TOKEN))
        .await
        .unwrap();
    child.frame(1).await;
    assert_eq!(child.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert!(matches!(
        next(&mut client, Duration::from_secs(5)).await,
        Some(Message::Binary(_))
    ));
    hub.remove_channel("2");
    let closed = next(&mut client, Duration::from_secs(2)).await;
    assert!(
        matches!(closed, Some(Message::Close(_))),
        "removed monitor client still owns its socket: {closed:?}"
    );
    stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_client_never_stalls_the_child_and_gets_the_newest_frame() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("launch-token".into());
    let (port, stop) = server(hub).await;
    let child = Child::connect(&tap, "launch-token", MonitorSource::Program).await;
    let mut client = ws(port, "/ws/monitor/1/program", Some(TOKEN))
        .await
        .unwrap();
    child.frame(1).await;
    assert_eq!(child.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(1).into())
    );
    // The client sends no "next"; the child keeps going and gets every credit back.
    for k in 2..=20 {
        child.frame(k).await;
        assert_eq!(
            child.credit().await,
            Some(MonitorDown::Credit { n: 1 }),
            "credit for frame {k}"
        );
    }
    client.send(Message::Text(NEXT.into())).await.unwrap();
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(20).into()),
        "the newest frame, not the queue"
    );
    stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn no_signal_after_a_second_without_a_frame_and_preview_has_a_route() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("launch-token".into());
    let (port, stop) = server(hub).await;
    // Preview: route and plumbing, no source yet (TODO(M3)).
    let mut preview = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    let t0 = std::time::Instant::now();
    assert_eq!(
        next(&mut preview, Duration::from_secs(5)).await.unwrap(),
        Message::Text(NO_SIGNAL.into())
    );
    assert!(
        t0.elapsed() >= Duration::from_millis(900),
        "{:?}",
        t0.elapsed()
    );
    // Program: a frame, then silence → no_signal once; a new frame resumes.
    let child = Child::connect(&tap, "launch-token", MonitorSource::Program).await;
    let mut client = ws(port, "/ws/monitor/1/program", Some(TOKEN))
        .await
        .unwrap();
    child.frame(1).await;
    child.credit().await;
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(1).into())
    );
    client.send(Message::Text(NEXT.into())).await.unwrap();
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(NO_SIGNAL.into())
    );
    assert_eq!(
        next(&mut client, Duration::from_millis(1500)).await,
        None,
        "no_signal is sent once per silence"
    );
    child.frame(2).await;
    child.credit().await;
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(2).into())
    );
    stop.notify_one();
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_token_frames_are_dropped_and_the_route_is_gated() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("launch-token".into());
    let (port, stop) = server(hub.clone()).await;
    // A child with the wrong launch token is refused: its frames never reach the hub.
    let bad = Child::connect(&tap, "stale-token", MonitorSource::Program).await;
    // The engine may already have closed the refused connection: on Windows the write then
    // fails with BrokenPipe (os error 232), on Unix it usually lands in the socket buffer.
    // Either way the frame must not reach the hub, which is what the asserts below check.
    let mut tx = &bad.stream;
    let frame = proto::encode_frame(&MonitorUp::Frame(MonitorFrame {
        k: 7,
        width: 480,
        height: 270,
        jpeg: jpeg(7),
    }))
    .unwrap();
    let _ = tx.write_all(&frame).await;
    let _ = tx.flush().await;
    assert_eq!(
        bad.credit().await,
        None,
        "refused: no credit, socket closed"
    );
    assert!(
        hub.subscribe("1", MonitorSource::Program)
            .unwrap()
            .borrow()
            .is_none()
    );
    // The WebSocket needs the UI token: header or `?token=`; and a known channel/source.
    assert_eq!(
        ws(port, "/ws/monitor/1/program", None).await.unwrap_err(),
        403
    );
    assert_eq!(
        ws(port, "/ws/monitor/1/program", Some("wrong"))
            .await
            .unwrap_err(),
        403
    );
    assert!(
        ws(port, &format!("/ws/monitor/1/program?token={TOKEN}"), None)
            .await
            .is_ok()
    );
    assert_eq!(
        ws(port, "/ws/monitor/2/program", Some(TOKEN))
            .await
            .unwrap_err(),
        404
    );
    assert_eq!(
        ws(port, "/ws/monitor/1/key", Some(TOKEN))
            .await
            .unwrap_err(),
        404
    );
    stop.notify_one();
}
