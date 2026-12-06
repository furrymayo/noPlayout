//! Monitor relay (M2-D6, PLAN §4.1, ADR 0013): the engine opens a second, monitor-only local
//! socket per channel (`NOPLAYOUT_MONITOR_NAME`), accepts the output process's
//! `MonitorUp::Hello` (same proto and token as its control `Hello`), keeps the newest JPEG per
//! channel and source, returns one credit per frame the moment it has taken it, and serves
//! `/ws/monitor/<channel>/<program|preview>`: one binary message per frame, one frame in
//! flight per client (the client answers text `"next"`), text `{"state":"no_signal"}` once
//! no frame has arrived for 1 s. A slow client never stalls the child: frames are replaced
//! in a `watch` cell, never queued.
//!
//! The listener outlives the output process: a respawned output (K5/K6) connects to the same
//! socket with its new launch token, which `children::launch` records on the [`Tap`].
//
// TODO(M3): the preview source has a route and a cell but no publisher; the preview browser
// does not exist yet (STATUS.md, "M2 (in progress)").

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use interprocess::local_socket::ListenerOptions;
use interprocess::local_socket::tokio::{Stream, prelude::*};
use noplayout_proto::{self as proto, MonitorDown, MonitorFrame, MonitorSource, MonitorUp};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;

/// `{"state":"no_signal"}` after this long without a frame.
pub const NO_SIGNAL_AFTER: Duration = Duration::from_secs(1);
/// The text a client sends to receive the next frame.
pub const NEXT: &str = "next";
/// The no-signal message, verbatim.
pub const NO_SIGNAL: &str = r#"{"state":"no_signal"}"#;

/// The newest frame of one source.
#[derive(Debug)]
pub struct Latest {
    pub frame: MonitorFrame,
    pub received: Instant,
    /// Relay sequence (per source, monotonic), so a client knows what it has sent.
    pub seq: u64,
}

type Cell = watch::Sender<Option<Arc<Latest>>>;

/// A channel's two sources.
#[derive(Debug)]
struct Cells {
    program: Cell,
    preview: Cell,
    listener: Option<tokio::task::AbortHandle>,
}

impl Cells {
    fn new() -> Self {
        Cells {
            program: watch::channel(None).0,
            preview: watch::channel(None).0,
            listener: None,
        }
    }

    fn get(&self, source: MonitorSource) -> &Cell {
        match source {
            MonitorSource::Program => &self.program,
            MonitorSource::Preview => &self.preview,
        }
    }
}

impl Drop for Cells {
    fn drop(&mut self) {
        if let Some(task) = self.listener.take() {
            task.abort();
        }
    }
}

#[derive(Debug, Default)]
struct Inner {
    cells: RwLock<HashMap<String, Cells>>,
}

/// The engine's monitor relay: one per engine, cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct Hub {
    inner: Arc<Inner>,
}

/// A channel's monitor socket, handed to `children::launch` for the child's environment.
#[derive(Debug, Clone)]
pub struct Tap {
    /// Local-socket name (`NOPLAYOUT_MONITOR_NAME`).
    pub socket: String,
    token: Arc<RwLock<Option<String>>>,
}

impl Tap {
    /// Record the launch token the next monitor `Hello` must carry.
    pub fn expect_token(&self, token: String) {
        match self.token.write() {
            Ok(mut t) => *t = Some(token),
            Err(p) => *p.into_inner() = Some(token),
        }
    }

    fn accepts(&self, token: &str) -> bool {
        let expected = match self.token.read() {
            Ok(t) => t.clone(),
            Err(p) => p.into_inner().clone(),
        };
        expected.is_some_and(|e| crate::hostbus::state::token_eq(token, &e))
    }
}

/// `program` / `preview` in the route.
pub fn parse_source(s: &str) -> Option<MonitorSource> {
    match s {
        "program" => Some(MonitorSource::Program),
        "preview" => Some(MonitorSource::Preview),
        _ => None,
    }
}

impl Hub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a channel's cells (program and preview) without a socket: tests and the
    /// preview plumbing.
    pub fn add_channel(&self, channel: &str) {
        let mut cells = self.inner.cells.write().unwrap_or_else(|p| p.into_inner());
        cells.entry(channel.to_owned()).or_insert_with(Cells::new);
    }

    /// Drop the cells, listener, and connected child readers for this channel.
    pub fn remove_channel(&self, channel: &str) {
        self.inner
            .cells
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .remove(channel);
    }

    /// Open the channel's monitor socket and start accepting its child. The returned [`Tap`]
    /// goes into the output process's `Launch`.
    pub fn listen(&self, channel: &str) -> std::io::Result<Tap> {
        self.add_channel(channel);
        let socket = format!(
            "noplayout-mon-{}-{}.sock",
            std::process::id(),
            &crate::new_token()[20..]
        );
        let name = proto::socket_name(&socket)?;
        let listener = ListenerOptions::new().name(name).create_tokio()?;
        let tap = Tap {
            socket,
            token: Arc::new(RwLock::new(None)),
        };
        let hub = self.clone();
        let accept_channel = channel.to_owned();
        let accept_tap = tap.clone();
        let task = tokio::spawn(async move {
            let channel = accept_channel;
            // Aborting the listener drops this set and closes its connected child sockets.
            let mut children = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    result = listener.accept() => match result {
                        Ok(stream) => { children.spawn(hub.clone().serve_child(
                            channel.clone(), stream, accept_tap.clone(),
                        )); }
                        Err(e) => {
                            tracing::warn!(channel, "monitor socket accept failed: {e}");
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    },
                    _ = children.join_next(), if !children.is_empty() => {}
                }
            }
        });
        let mut cells = self.inner.cells.write().unwrap_or_else(|p| p.into_inner());
        if let Some(c) = cells.get_mut(channel) {
            if let Some(old) = c.listener.replace(task.abort_handle()) {
                old.abort();
            }
        } else {
            task.abort();
        }
        Ok(tap)
    }

    /// Store a frame as the newest of its source (tests and the child reader).
    pub fn publish(&self, channel: &str, source: MonitorSource, frame: MonitorFrame) -> bool {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        let Some(cell) = cells.get(channel).map(|c| c.get(source)) else {
            return false;
        };
        let seq = cell.borrow().as_ref().map_or(0, |l| l.seq) + 1;
        cell.send_replace(Some(Arc::new(Latest {
            frame,
            received: Instant::now(),
            seq,
        })));
        true
    }

    /// Follow a source's newest frame; `None` for an unknown channel.
    pub fn subscribe(
        &self,
        channel: &str,
        source: MonitorSource,
    ) -> Option<watch::Receiver<Option<Arc<Latest>>>> {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        cells.get(channel).map(|c| c.get(source).subscribe())
    }

    /// One child connection on the monitor socket: `Hello`, then frames, each answered with
    /// one credit as soon as it is stored.
    async fn serve_child(self, channel: String, stream: Stream, tap: Tap) {
        let source = match read_monitor(&stream).await {
            Ok(MonitorUp::Hello {
                proto: version,
                token,
                source,
            }) => {
                if version != proto::PROTO_VERSION {
                    tracing::error!(
                        channel,
                        theirs = version,
                        ours = proto::PROTO_VERSION,
                        "monitor connection refused: protocol mismatch"
                    );
                    return;
                }
                if !tap.accepts(&token) {
                    tracing::warn!(channel, "monitor connection refused: wrong launch token");
                    return;
                }
                source
            }
            Ok(other) => {
                tracing::warn!(channel, ?other, "monitor connection refused: not a Hello");
                return;
            }
            Err(e) => {
                tracing::debug!(channel, "monitor connection closed before Hello: {e}");
                return;
            }
        };
        tracing::info!(channel, ?source, "monitor source connected");
        loop {
            match read_monitor(&stream).await {
                Ok(MonitorUp::Frame(f)) => {
                    self.publish(&channel, source, f);
                    if let Err(e) = write_monitor(&stream, &MonitorDown::Credit { n: 1 }).await {
                        tracing::debug!(channel, "monitor credit not sent: {e}");
                        return;
                    }
                }
                Ok(other) => tracing::warn!(channel, ?other, "unexpected monitor message"),
                Err(e) => {
                    tracing::info!(channel, ?source, "monitor source disconnected: {e}");
                    return;
                }
            }
        }
    }

    /// Serve one `/ws/monitor/<channel>/<source>` client (already authorised).
    pub async fn serve_ws(self, channel: String, source: MonitorSource, mut socket: WebSocket) {
        let Some(mut rx) = self.subscribe(&channel, source) else {
            let _ = socket
                .send(Message::Close(Some(CloseFrame {
                    code: crate::hostbus::wire::close::NO_CHANNEL,
                    reason: "unknown channel".into(),
                })))
                .await;
            return;
        };
        let connected = Instant::now();
        let mut sent_seq = 0u64;
        let mut no_signal_sent = false;
        loop {
            let newest = rx.borrow_and_update().clone();
            if let Some(l) = newest.as_ref().filter(|l| l.seq != sent_seq) {
                if socket
                    .send(Message::Binary(l.frame.jpeg.clone().into()))
                    .await
                    .is_err()
                {
                    return;
                }
                sent_seq = l.seq;
                no_signal_sent = false;
                // One frame in flight: wait for the client's "next".
                loop {
                    tokio::select! {
                        changed = rx.changed() => if changed.is_err() {
                            let _ = socket.send(Message::Close(None)).await;
                            return;
                        },
                        msg = socket.recv() => match msg {
                            Some(Ok(Message::Text(t))) if t.trim() == NEXT => break,
                            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                            Some(Ok(_)) => {}
                        },
                    }
                }
                continue;
            }
            // Nothing new to send: no-signal after 1 s without a frame, else wait for one.
            let since = newest.as_ref().map_or(connected, |l| l.received);
            let silent = since.elapsed();
            if silent >= NO_SIGNAL_AFTER {
                if !no_signal_sent {
                    if socket.send(Message::Text(NO_SIGNAL.into())).await.is_err() {
                        return;
                    }
                    no_signal_sent = true;
                }
                tokio::select! {
                    r = rx.changed() => if r.is_err() { return },
                    m = socket.recv() => if closed(m) { return },
                }
            } else {
                tokio::select! {
                    r = rx.changed() => if r.is_err() { return },
                    _ = tokio::time::sleep(NO_SIGNAL_AFTER - silent) => {},
                    m = socket.recv() => if closed(m) { return },
                }
            }
        }
    }
}

fn closed(m: Option<Result<Message, axum::Error>>) -> bool {
    matches!(m, Some(Ok(Message::Close(_))) | Some(Err(_)) | None)
}

async fn read_monitor(stream: &Stream) -> Result<MonitorUp, proto::FrameError> {
    let mut rx = stream;
    let mut prefix = [0u8; 4];
    rx.read_exact(&mut prefix).await?;
    let len = proto::frame_len(prefix)?;
    let mut body = vec![0u8; len];
    rx.read_exact(&mut body).await?;
    proto::decode_body(&body)
}

async fn write_monitor(stream: &Stream, msg: &MonitorDown) -> Result<(), proto::FrameError> {
    let mut tx = stream;
    let frame = proto::encode_frame(msg)?;
    tx.write_all(&frame).await?;
    tx.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn removed_monitor_closes_subscriptions_and_socket_without_affecting_other_channels() {
        let hub = Hub::new();
        let tap = hub.listen("1").unwrap();
        hub.add_channel("2");
        let mut rx = hub.subscribe("1", MonitorSource::Program).unwrap();
        hub.remove_channel("1");
        assert!(hub.subscribe("1", MonitorSource::Program).is_none());
        assert!(rx.changed().await.is_err());
        assert!(hub.subscribe("2", MonitorSource::Program).is_some());
        tokio::task::yield_now().await;
        let connect = Stream::connect(proto::socket_name(&tap.socket).unwrap()).await;
        assert!(connect.is_err());
    }

    #[tokio::test]
    async fn newest_frame_wins_and_sequence_counts() {
        let hub = Hub::new();
        hub.add_channel("1");
        assert!(hub.subscribe("1", MonitorSource::Program).is_some());
        assert!(hub.subscribe("1", MonitorSource::Preview).is_some());
        assert!(hub.subscribe("2", MonitorSource::Program).is_none());
        assert!(!hub.publish("2", MonitorSource::Program, frame(1)));
        let rx = hub.subscribe("1", MonitorSource::Program).unwrap();
        assert!(rx.borrow().is_none());
        for k in 1..=5 {
            assert!(hub.publish("1", MonitorSource::Program, frame(k)));
        }
        let l = rx.borrow().clone().unwrap();
        assert_eq!((l.frame.k, l.seq), (5, 5));
        assert!(
            hub.subscribe("1", MonitorSource::Preview)
                .unwrap()
                .borrow()
                .is_none(),
            "sources are separate"
        );
    }

    fn frame(k: u64) -> MonitorFrame {
        MonitorFrame {
            k,
            width: 480,
            height: 270,
            jpeg: vec![0xff, 0xd8, k as u8, 0xff, 0xd9],
        }
    }

    #[test]
    fn source_names_and_token_check() {
        assert_eq!(parse_source("program"), Some(MonitorSource::Program));
        assert_eq!(parse_source("preview"), Some(MonitorSource::Preview));
        assert_eq!(parse_source("key"), None);
        let tap = Tap {
            socket: "x".into(),
            token: Arc::new(RwLock::new(None)),
        };
        assert!(!tap.accepts("t"), "no token recorded yet: refuse");
        tap.expect_token("t".into());
        assert!(tap.accepts("t"));
        assert!(!tap.accepts("u"));
        tap.expect_token("v".into());
        assert!(!tap.accepts("t"), "a respawn's token replaces the old one");
        assert!(tap.accepts("v"));
    }
}
