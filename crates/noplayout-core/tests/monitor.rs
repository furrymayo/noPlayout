//! Monitor relay end to end (M2-D6): a fake output process on the monitor socket → the engine →
//! a WebSocket client; credits returned per frame; a slow client never stalls the child
//! (frames are replaced, not queued); no-signal after 1 s; loopback + UI token.

use futures_util::{SinkExt, StreamExt};
use interprocess::local_socket::tokio::{Stream, prelude::*};
use noplayout_core::health::HealthState;
use noplayout_core::http::{self, ApiState};
use noplayout_core::monitor::{Hub, NEXT, NO_SIGNAL, PreviewState, Tap};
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
        token: noplayout_core::token::LaunchToken::fixed(Some(TOKEN.into())),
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
    // Preview (ADR 0124 §3): before any standby hosts a preview the client gets the state
    // frame `restarting`, and no `no_signal` on top of it however long it waits.
    let mut preview = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    assert_eq!(
        next(&mut preview, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    assert_eq!(
        next(&mut preview, Duration::from_millis(1500)).await,
        None,
        "a restarting preview is not also `no_signal`"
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

/// ADR 0124 §3: the preview client sees the supervisor's states (`restarting`, `unavailable`)
/// and `ok` when frames flow again; a frame while the standby is off is dropped; the standby
/// renderer's own launch token is accepted beside the output's on the same socket.
#[tokio::test(flavor = "multi_thread")]
async fn preview_client_sees_state_frames_and_frames_turn_the_state_ok() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("output-token".into());
    tap.expect_token("renderer-token".into());
    hub.set_preview_source("1", Some("renderer-token".into()));
    let (port, stop) = server(hub.clone()).await;
    let mut client = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    // No standby: unavailable; a stray preview frame is dropped (no credit lost: it is
    // still answered, and the client sees no picture).
    hub.set_preview_state("1", PreviewState::Unavailable);
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Unavailable.frame().into())
    );
    let renderer = Child::connect(&tap, "renderer-token", MonitorSource::Preview).await;
    renderer.frame(1).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(next(&mut client, Duration::from_millis(500)).await, None);
    // A standby is being built, then its preview paints: `ok`, then the frame.
    hub.set_preview_state("1", PreviewState::Restarting);
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    renderer.frame(2).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Ok.frame().into())
    );
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(2).into())
    );
    // A cued item at rest paints once: the preview route never says `no_signal` (R-D2 #1).
    client.send(Message::Text(NEXT.into())).await.unwrap();
    assert_eq!(
        next(&mut client, Duration::from_millis(1500)).await,
        None,
        "no `no_signal` on the preview route, whatever the silence"
    );
    // Promotion: the supervisor says restarting and forgets the source; a frame still in
    // flight from the promoted renderer is credited but neither stored nor turns the state
    // back to `ok` (R-D2 #2).
    hub.set_preview_state("1", PreviewState::Restarting);
    hub.set_preview_source("1", None);
    renderer.frame(3).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    assert_eq!(
        next(&mut client, Duration::from_millis(1500)).await,
        None,
        "restarting: no `no_signal`, no stale picture"
    );
    assert_eq!(hub.preview_state("1"), Some(PreviewState::Restarting));
    // The replacement standby is named; its frame makes the preview ok again.
    let replacement = Child::connect(&tap, "output-token", MonitorSource::Preview).await;
    hub.set_preview_source("1", Some("output-token".into()));
    replacement.frame(4).await;
    assert_eq!(
        replacement.credit().await,
        Some(MonitorDown::Credit { n: 1 })
    );
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Ok.frame().into())
    );
    assert_eq!(
        next(&mut client, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(4).into())
    );
    // The output's token still works on the same socket.
    let output = Child::connect(&tap, "output-token", MonitorSource::Program).await;
    output.frame(9).await;
    assert_eq!(output.credit().await, Some(MonitorDown::Credit { n: 1 }));
    stop.notify_one();
}

/// Preview monitor credits (ADR 0124 §1): a preview client that never returns `next` gets no
/// further frames, the renderer still gets every credit back (it never blocks on a browser),
/// and the program monitor is unaffected.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_client_withholding_credit_gets_no_frames_and_never_blocks_the_program_monitor() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("output-token".into());
    tap.expect_token("renderer-token".into());
    hub.set_preview_source("1", Some("renderer-token".into()));
    let (port, stop) = server(hub).await;
    let output = Child::connect(&tap, "output-token", MonitorSource::Program).await;
    let renderer = Child::connect(&tap, "renderer-token", MonitorSource::Preview).await;
    let mut preview = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    let mut program = ws(port, "/ws/monitor/1/program", Some(TOKEN))
        .await
        .unwrap();
    assert_eq!(
        next(&mut preview, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    renderer.frame(1).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut preview, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Ok.frame().into())
    );
    assert_eq!(
        next(&mut preview, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(1).into())
    );
    // The preview client withholds `next`; the renderer keeps painting and is credited.
    for k in 2..=12 {
        renderer.frame(k).await;
        assert_eq!(
            renderer.credit().await,
            Some(MonitorDown::Credit { n: 1 }),
            "preview credit for frame {k}"
        );
    }
    assert_eq!(
        next(&mut preview, Duration::from_millis(300)).await,
        None,
        "no frame without `next`"
    );
    // The program monitor flows as before.
    for k in 1..=3 {
        output.frame(100 + k).await;
        assert_eq!(output.credit().await, Some(MonitorDown::Credit { n: 1 }));
        assert_eq!(
            next(&mut program, Duration::from_secs(5)).await.unwrap(),
            Message::Binary(jpeg(100 + k).into())
        );
        program.send(Message::Text(NEXT.into())).await.unwrap();
    }
    preview.send(Message::Text(NEXT.into())).await.unwrap();
    assert_eq!(
        next(&mut preview, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(12).into()),
        "the newest preview frame, not the queue"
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

/// D-056 option A (ADR 0124 amendment 2026-12-13): the relay is the one home of "is anyone
/// watching the preview". It counts a channel's `/ws/monitor/<ch>/preview` clients, 0 → 1 → 2 →
/// 1 → 0 as they connect and leave (a polite close and an abrupt drop alike), never counts
/// program clients, and lets the supervisor follow the count. `clear_preview_frame` (sent with a
/// pause) empties the preview cell and keeps the state `ok`, so a client arriving later gets the
/// state frame and no picture until the next publish; the relay sequence stays monotonic across
/// a clear, so a client that saw the one frame before it still gets the first frame after it.
#[tokio::test(flavor = "multi_thread")]
async fn preview_viewers_are_counted_and_a_cleared_frame_is_never_resent() {
    let hub = Hub::new();
    let tap = hub.listen("1").unwrap();
    tap.expect_token("output-token".into());
    tap.expect_token("renderer-token".into());
    hub.set_preview_source("1", Some("renderer-token".into()));
    let (port, stop) = server(hub.clone()).await;
    assert_eq!(hub.preview_viewers("1"), Some(0));
    assert_eq!(hub.preview_viewers("9"), None, "unknown channel");
    assert!(hub.subscribe_preview_viewers("9").is_none());
    let mut viewers = hub.subscribe_preview_viewers("1").unwrap();
    let count = |want: usize, viewers: &mut tokio::sync::watch::Receiver<usize>| {
        let mut rx = viewers.clone();
        async move {
            assert!(
                tokio::time::timeout(Duration::from_secs(5), rx.wait_for(|n| *n == want))
                    .await
                    .is_ok(),
                "preview viewer count never reached {want}: {}",
                *rx.borrow()
            );
        }
    };
    // A program client, proven served (it receives a frame), is not a preview viewer.
    let output = Child::connect(&tap, "output-token", MonitorSource::Program).await;
    let mut program = ws(port, "/ws/monitor/1/program", Some(TOKEN))
        .await
        .unwrap();
    output.frame(1).await;
    assert_eq!(output.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut program, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(1).into())
    );
    assert_eq!(hub.preview_viewers("1"), Some(0));
    // Two preview viewers connect: 1, then 2 (the state frame proves each is being served).
    let mut a = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    assert_eq!(
        next(&mut a, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    count(1, &mut viewers).await;
    let mut b = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    assert_eq!(
        next(&mut b, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Restarting.frame().into())
    );
    count(2, &mut viewers).await;
    assert_eq!(hub.preview_viewers("1"), Some(2));
    // One leaves politely, the other drops abruptly (no Close frame, the TCP socket just goes).
    a.close(None).await.unwrap();
    drop(a);
    count(1, &mut viewers).await;
    drop(b);
    count(0, &mut viewers).await;
    assert_eq!(hub.preview_viewers("1"), Some(0));
    // The program client is still served and still not counted.
    program.send(Message::Text(NEXT.into())).await.unwrap();
    output.frame(2).await;
    assert_eq!(output.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut program, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(2).into())
    );
    assert_eq!(hub.preview_viewers("1"), Some(0));

    // A pause: the preview cell is cleared, the state stays `ok`.
    let renderer = Child::connect(&tap, "renderer-token", MonitorSource::Preview).await;
    renderer.frame(1).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(hub.preview_state("1"), Some(PreviewState::Ok));
    assert!(hub.clear_preview_frame("1"));
    assert!(!hub.clear_preview_frame("9"), "unknown channel");
    assert_eq!(
        hub.preview_state("1"),
        Some(PreviewState::Ok),
        "a pause is not a restart: the state is kept"
    );
    assert!(
        hub.subscribe("1", MonitorSource::Preview)
            .unwrap()
            .borrow()
            .is_none(),
        "the cell is empty"
    );
    // A viewer arriving after the pause: the state frame, then no picture from before it.
    let mut c = ws(port, "/ws/monitor/1/preview", Some(TOKEN))
        .await
        .unwrap();
    assert_eq!(
        next(&mut c, Duration::from_secs(5)).await.unwrap(),
        Message::Text(PreviewState::Ok.frame().into())
    );
    assert_eq!(
        next(&mut c, Duration::from_millis(1000)).await,
        None,
        "no binary frame until the next publish"
    );
    count(1, &mut viewers).await;
    renderer.frame(2).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut c, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(2).into())
    );
    // Monotonic across a clear: `c` saw the first frame after the previous clear; after another
    // clear the next frame is still new to it.
    c.send(Message::Text(NEXT.into())).await.unwrap();
    assert!(hub.clear_preview_frame("1"));
    renderer.frame(3).await;
    assert_eq!(renderer.credit().await, Some(MonitorDown::Credit { n: 1 }));
    assert_eq!(
        next(&mut c, Duration::from_secs(5)).await.unwrap(),
        Message::Binary(jpeg(3).into()),
        "the relay sequence restarted after the clear and the frame was mistaken for one already sent"
    );
    stop.notify_one();
}
