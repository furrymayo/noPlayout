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
//! socket with its new launch token, which `children::launch` records on the [`Tap`]. The
//! channel's two renderers connect to the same socket for the preview source (M4, ADR 0124),
//! so the tap keeps every live child's token, not just the latest.
//!
//! Preview state (ADR 0124 §3): the preview source also carries a state the supervisor sets,
//! sent to `/ws/monitor/<ch>/preview` clients as a text frame: `{"state":"restarting"}` while
//! no standby hosts a preview (start, rebuild after a promotion), `{"state":"ok"}` once frames
//! flow again (set by the first published preview frame), `{"state":"unavailable"}` when the
//! standby is off (`NOPLAYOUT_STANDBY=0`). The app shows UI.md §2.9 "Preview restarting…". The
//! state frames are the preview's only "no picture" reason: the preview route never sends
//! `no_signal` (a cued item at rest paints once, by design). The supervisor also names the
//! preview's source (the standby's launch token, [`Hub::set_preview_source`]); preview frames
//! from any other child are dropped, credit returned, so a promoted renderer's last paint can
//! never turn `restarting` back into `ok`.

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use interprocess::local_socket::ListenerOptions;
use interprocess::local_socket::tokio::{Stream, prelude::*};
use noplayout_proto::{self as proto, MonitorDown, MonitorFrame, MonitorSource, MonitorUp};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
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
/// Launch tokens a [`Tap`] remembers: the output plus two renderers, with room for the
/// replacements a recovery launches before the old children's sockets are gone.
const TAP_TOKENS: usize = 8;

/// The preview source's state (ADR 0124 §3), serialized as the monitor's text frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewState {
    /// No standby hosts a preview yet (start-up, or the rebuild after a promotion).
    #[default]
    Restarting,
    /// Preview frames are flowing.
    Ok,
    /// The standby is off (`NOPLAYOUT_STANDBY=0`): there is no preview on this channel.
    Unavailable,
    /// Same unavailable wire state, with the additive D-056 reason.
    UnavailableOff,
}

impl PreviewState {
    /// The text frame a preview client gets: `{"state":"restarting"}` and so on.
    pub fn frame(self) -> String {
        if self == Self::UnavailableOff {
            return r#"{"state":"unavailable","reason":"off"}"#.into();
        }
        format!(
            r#"{{"state":"{}"}}"#,
            match self {
                PreviewState::Restarting => "restarting",
                PreviewState::Ok => "ok",
                PreviewState::Unavailable | PreviewState::UnavailableOff => "unavailable",
            }
        )
    }
}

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
    /// Relay sequence counters, one per source: monotonic for the channel's life, so a client
    /// that saw the frame before a [`Hub::clear_preview_frame`] never mistakes the first frame
    /// after it for one already sent.
    program_seq: AtomicU64,
    preview_seq: AtomicU64,
    /// The preview source's state (ADR 0124 §3).
    preview_state: watch::Sender<PreviewState>,
    /// The launch token of the child whose preview frames count (the standby the supervisor
    /// asked to open a preview); `None`: no preview source, every preview frame is dropped.
    preview_source: RwLock<Option<String>>,
    /// Connected `/ws/monitor/<ch>/preview` clients (D-056 option A, ADR 0124 amendment
    /// 2026-12-13): the one home of "is anyone watching the preview". Held in an `Arc` so a
    /// client's [`ViewerGuard`] outlives a removed channel's cells.
    preview_viewers: Arc<watch::Sender<usize>>,
    listener: Option<tokio::task::AbortHandle>,
}

impl Cells {
    fn new() -> Self {
        Cells {
            program: watch::channel(None).0,
            preview: watch::channel(None).0,
            program_seq: AtomicU64::new(0),
            preview_seq: AtomicU64::new(0),
            preview_state: watch::channel(PreviewState::default()).0,
            preview_source: RwLock::new(None),
            preview_viewers: Arc::new(watch::channel(0).0),
            listener: None,
        }
    }

    fn get(&self, source: MonitorSource) -> &Cell {
        match source {
            MonitorSource::Program => &self.program,
            MonitorSource::Preview => &self.preview,
        }
    }

    fn next_seq(&self, source: MonitorSource) -> u64 {
        match source {
            MonitorSource::Program => &self.program_seq,
            MonitorSource::Preview => &self.preview_seq,
        }
        .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}

/// One counted preview client: `+1` on creation, `-1` on drop, so every way a client's task
/// ends (close, error, task cancel) uncounts it.
struct ViewerGuard(Arc<watch::Sender<usize>>);

impl ViewerGuard {
    fn new(viewers: Arc<watch::Sender<usize>>) -> Self {
        viewers.send_modify(|n| *n += 1);
        Self(viewers)
    }
}

impl Drop for ViewerGuard {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n = n.saturating_sub(1));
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
    /// The launch tokens of the channel's live children (output, two renderers), newest last;
    /// at most [`TAP_TOKENS`], the oldest forgotten first.
    tokens: Arc<RwLock<VecDeque<String>>>,
}

impl Tap {
    /// Record a launch token a monitor `Hello` may carry (every child of the channel connects
    /// to the same socket: the output for the program source, each renderer for the preview).
    pub fn expect_token(&self, token: String) {
        let mut tokens = self.tokens.write().unwrap_or_else(|p| p.into_inner());
        tokens.retain(|t| *t != token);
        if tokens.len() >= TAP_TOKENS {
            tokens.pop_front();
        }
        tokens.push_back(token);
    }

    fn accepts(&self, token: &str) -> bool {
        self.tokens
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|e| crate::hostbus::state::token_eq(token, e))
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
            tokens: Arc::new(RwLock::new(VecDeque::new())),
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

    /// Store a frame as the newest of its source (the child reader and tests). `token` is the
    /// sending child's launch token. A preview frame counts only from the preview source the
    /// supervisor named ([`Hub::set_preview_source`]) and while the standby is not off; it then
    /// also turns the preview state to `ok` ("frames flow again", ADR 0124 §3). Any other
    /// preview frame (a promoted renderer's last paint, a retired standby's) is dropped: it is
    /// not stored and cannot change the state. The caller still returns the credit.
    pub fn publish(
        &self,
        channel: &str,
        source: MonitorSource,
        token: Option<&str>,
        frame: MonitorFrame,
    ) -> bool {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        let Some(cells) = cells.get(channel) else {
            return false;
        };
        if source == MonitorSource::Preview {
            let from_source = {
                let src = cells
                    .preview_source
                    .read()
                    .unwrap_or_else(|p| p.into_inner());
                match (src.as_deref(), token) {
                    (Some(s), Some(t)) => crate::hostbus::state::token_eq(s, t),
                    _ => false,
                }
            };
            if !from_source {
                tracing::debug!(
                    channel,
                    "preview frame from a child that is not the preview source: dropped"
                );
                return false;
            }
            if matches!(
                *cells.preview_state.borrow(),
                PreviewState::Unavailable | PreviewState::UnavailableOff
            ) {
                tracing::debug!(channel, "preview frame while the standby is off: dropped");
                return false;
            }
            cells.preview_state.send_if_modified(|s| {
                let changed = *s != PreviewState::Ok;
                *s = PreviewState::Ok;
                changed
            });
        }
        let seq = cells.next_seq(source);
        cells.get(source).send_replace(Some(Arc::new(Latest {
            frame,
            received: Instant::now(),
            seq,
        })));
        true
    }

    /// Drop the channel's cached preview frame (D-056 option A): the supervisor calls this when
    /// it pauses the preview, so a viewer arriving later never sees a picture from before the
    /// pause. The state is kept (a pause is not a restart); the next published frame fills the
    /// cell again with a sequence that continues from before. `false` for an unknown channel.
    pub fn clear_preview_frame(&self, channel: &str) -> bool {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        let Some(cells) = cells.get(channel) else {
            return false;
        };
        cells.preview.send_replace(None);
        true
    }

    /// How many `/ws/monitor/<channel>/preview` clients are connected; `None` for an unknown
    /// channel. Program clients are not counted.
    pub fn preview_viewers(&self, channel: &str) -> Option<usize> {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        cells.get(channel).map(|c| *c.preview_viewers.borrow())
    }

    /// Follow the channel's preview viewer count (the supervisor's pause/resume signal).
    pub fn subscribe_preview_viewers(&self, channel: &str) -> Option<watch::Receiver<usize>> {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        cells.get(channel).map(|c| c.preview_viewers.subscribe())
    }

    fn preview_viewer_guard(&self, channel: &str) -> Option<ViewerGuard> {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        cells
            .get(channel)
            .map(|c| ViewerGuard::new(c.preview_viewers.clone()))
    }

    /// The supervisor's word on the preview (ADR 0124 §3): `Restarting` when the standby that
    /// hosted it is promoted or rebuilt, `Unavailable` when there is no standby. `Ok` is set by
    /// the frames themselves ([`Hub::publish`]); the supervisor never claims frames flow.
    pub fn set_preview_state(&self, channel: &str, state: PreviewState) -> bool {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        let Some(cells) = cells.get(channel) else {
            return false;
        };
        cells.preview_state.send_if_modified(|s| {
            let changed = *s != state;
            *s = state;
            changed
        });
        true
    }

    /// Name the child whose frames are the channel's preview (ADR 0124 §3): the standby's
    /// launch token when the supervisor sends it `OpenPreview`; `None` when that standby is
    /// promoted, rebuilt or retired, so a frame still in flight from it is dropped.
    pub fn set_preview_source(&self, channel: &str, token: Option<String>) -> bool {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        let Some(cells) = cells.get(channel) else {
            return false;
        };
        *cells
            .preview_source
            .write()
            .unwrap_or_else(|p| p.into_inner()) = token;
        true
    }

    /// The preview state as last set or observed; `None` for an unknown channel.
    pub fn preview_state(&self, channel: &str) -> Option<PreviewState> {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        cells.get(channel).map(|c| *c.preview_state.borrow())
    }

    fn subscribe_preview_state(&self, channel: &str) -> Option<watch::Receiver<PreviewState>> {
        let cells = self.inner.cells.read().unwrap_or_else(|p| p.into_inner());
        cells.get(channel).map(|c| c.preview_state.subscribe())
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
        let (source, token) = match read_monitor(&stream).await {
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
                (source, token)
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
                    self.publish(&channel, source, Some(&token), f);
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
    ///
    /// Preview clients (ADR 0124 §3) also get the state as a text frame: the current one on
    /// connect and every change, and never `no_signal` (the state frames are the preview's only
    /// "no picture" reason; a cued item at rest paints once). Program clients see no state
    /// frames and keep the M2 `no_signal` contract unchanged. A preview client is counted as a
    /// viewer for the whole life of this call (D-056 option A): the guard below uncounts it on
    /// every exit path, a cancelled task included.
    pub async fn serve_ws(self, channel: String, source: MonitorSource, socket: &mut WebSocket) {
        let Some(mut rx) = self.subscribe(&channel, source) else {
            let _ = socket
                .send(Message::Close(Some(CloseFrame {
                    code: crate::hostbus::wire::close::NO_CHANNEL,
                    reason: "unknown channel".into(),
                })))
                .await;
            return;
        };
        let _viewer = match source {
            MonitorSource::Preview => self.preview_viewer_guard(&channel),
            MonitorSource::Program => None,
        };
        // The preview's state cell; a program client follows a cell that never changes (its
        // sender lives as long as this task, so `changed()` below never resolves for it).
        let (_program_state, program_rx) = watch::channel(PreviewState::Ok);
        let mut state_rx = match source {
            MonitorSource::Preview => self.subscribe_preview_state(&channel),
            MonitorSource::Program => None,
        }
        .unwrap_or(program_rx);
        let mut state = *state_rx.borrow_and_update();
        if source == MonitorSource::Preview
            && socket
                .send(Message::Text(state.frame().into()))
                .await
                .is_err()
        {
            return;
        }
        let connected = Instant::now();
        let mut sent_seq = 0u64;
        let mut no_signal_sent = false;
        // `watch::Receiver::changed()` marks the value seen, so a state change that woke a
        // `select!` below is remembered here until the frame is sent.
        let mut state_dirty = false;
        loop {
            if state_dirty || state_rx.has_changed().unwrap_or(false) {
                state_dirty = false;
                state = *state_rx.borrow_and_update();
                if socket
                    .send(Message::Text(state.frame().into()))
                    .await
                    .is_err()
                {
                    return;
                }
            }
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
                // One frame in flight: wait for the client's "next". A state change meanwhile is
                // sent at the top of the loop, after the client asked.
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
            // Nothing new to send: the program route says no-signal after 1 s without a frame,
            // else waits for one. The preview route only ever says its state.
            let since = newest.as_ref().map_or(connected, |l| l.received);
            let silent = since.elapsed();
            if source == MonitorSource::Preview {
                tokio::select! {
                    r = rx.changed() => if r.is_err() { return },
                    r = state_rx.changed() => if r.is_err() { return } else { state_dirty = true },
                    m = socket.recv() => if closed(m) { return },
                }
            } else if silent >= NO_SIGNAL_AFTER {
                if !no_signal_sent {
                    if socket.send(Message::Text(NO_SIGNAL.into())).await.is_err() {
                        return;
                    }
                    no_signal_sent = true;
                }
                tokio::select! {
                    r = rx.changed() => if r.is_err() { return },
                    r = state_rx.changed() => if r.is_err() { return } else { state_dirty = true },
                    m = socket.recv() => if closed(m) { return },
                }
            } else {
                tokio::select! {
                    r = rx.changed() => if r.is_err() { return },
                    r = state_rx.changed() => if r.is_err() { return } else { state_dirty = true },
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
        assert!(!hub.publish("2", MonitorSource::Program, None, frame(1)));
        let rx = hub.subscribe("1", MonitorSource::Program).unwrap();
        assert!(rx.borrow().is_none());
        for k in 1..=5 {
            assert!(hub.publish("1", MonitorSource::Program, None, frame(k)));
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
            tokens: Arc::new(RwLock::new(VecDeque::new())),
        };
        assert!(!tap.accepts("t"), "no token recorded yet: refuse");
        tap.expect_token("t".into());
        assert!(tap.accepts("t"));
        assert!(!tap.accepts("u"));
        // ADR 0124: the output and both renderers share the socket, so every live child's
        // token is accepted, not only the latest launch's.
        tap.expect_token("v".into());
        assert!(tap.accepts("t") && tap.accepts("v"));
        for i in 0..TAP_TOKENS {
            tap.expect_token(format!("r{i}"));
        }
        assert!(!tap.accepts("t"), "the oldest tokens are forgotten");
        assert!(!tap.accepts("v"));
        assert!(tap.accepts("r0") && tap.accepts(&format!("r{}", TAP_TOKENS - 1)));
        tap.expect_token("r0".into());
        assert!(tap.accepts("r0"), "re-recording a token keeps one copy");
    }

    /// ADR 0124 §3: the preview state starts as `restarting`; the supervisor sets `restarting`
    /// and `unavailable`; only a published preview frame from the named preview source makes it
    /// `ok`; frames from any other child, or while the standby is off, are dropped. The program
    /// source has no state and no source check.
    #[test]
    fn preview_state_follows_the_supervisor_and_the_source_frames() {
        let hub = Hub::new();
        assert_eq!(hub.preview_state("1"), None);
        assert!(!hub.set_preview_state("1", PreviewState::Ok));
        assert!(!hub.set_preview_source("1", Some("sb".into())));
        hub.add_channel("1");
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Restarting));
        // No source named yet: a preview frame is a stray.
        assert!(!hub.publish("1", MonitorSource::Preview, Some("sb"), frame(1)));
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Restarting));
        assert!(hub.set_preview_source("1", Some("sb".into())));
        assert!(
            !hub.publish("1", MonitorSource::Preview, Some("old"), frame(1)),
            "another child's preview frame is dropped"
        );
        assert!(!hub.publish("1", MonitorSource::Preview, None, frame(1)));
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Restarting));
        assert!(hub.publish("1", MonitorSource::Preview, Some("sb"), frame(1)));
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Ok));
        // Promotion: the supervisor says restarting and forgets the source; the promoted
        // renderer's last paint lands after that and changes nothing.
        assert!(hub.set_preview_state("1", PreviewState::Restarting));
        assert!(hub.set_preview_source("1", None));
        assert!(!hub.publish("1", MonitorSource::Preview, Some("sb"), frame(2)));
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Restarting));
        assert!(
            hub.set_preview_state("1", PreviewState::Restarting),
            "the channel is known (an unchanged state is no error)"
        );
        assert!(hub.publish("1", MonitorSource::Program, Some("out"), frame(2)));
        assert_eq!(
            hub.preview_state("1"),
            Some(PreviewState::Restarting),
            "program frames say nothing about the preview"
        );
        // The replacement standby is named: its frame makes the preview ok again.
        hub.set_preview_source("1", Some("sb2".into()));
        assert!(hub.publish("1", MonitorSource::Preview, Some("sb2"), frame(3)));
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Ok));
        assert!(hub.set_preview_state("1", PreviewState::Unavailable));
        assert!(
            !hub.publish("1", MonitorSource::Preview, Some("sb2"), frame(4)),
            "a stray preview frame with the standby off is dropped"
        );
        assert_eq!(hub.preview_state("1"), Some(PreviewState::Unavailable));
        assert_eq!(
            hub.subscribe("1", MonitorSource::Preview)
                .unwrap()
                .borrow()
                .as_ref()
                .map(|l| l.frame.k),
            Some(3)
        );
        assert_eq!(
            PreviewState::Restarting.frame(),
            r#"{"state":"restarting"}"#
        );
        assert_eq!(PreviewState::Ok.frame(), r#"{"state":"ok"}"#);
        assert_eq!(
            PreviewState::Unavailable.frame(),
            r#"{"state":"unavailable"}"#
        );
    }
}
