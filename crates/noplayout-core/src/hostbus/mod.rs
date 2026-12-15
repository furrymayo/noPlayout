//! The engine side of the host protocol (PLAN §4.3, §2.13.2, §2.14): one actor per channel
//! owning a [`state::ChannelState`], the `/ws/host/<channel>` socket handler, and the on-air
//! journal file.

pub mod onair;
pub mod state;
pub mod wire;

#[cfg(test)]
mod tests;

#[cfg(noplayout_m5_identity)]
use crate::m5_identity::wire::message as encode_page_message;
use crate::time::TimeSource;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
#[cfg(not(noplayout_m5_identity))]
use serde_json::to_string as encode_page_message;
use state::{
    ChannelState, CmdError, Command, ConnId, Counters, Dispatched, InstanceView, LayersView,
    LoadOrigin, Out,
};
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use wire::{HostDown, HostUp, PageResult, Register, close};

/// Per-page outbound queue depth. A page this far behind is closed and resyncs by snapshot.
const PAGE_QUEUE: usize = 4096;
/// `TimeSync` period (§4.3).
const TIME_SYNC: Duration = Duration::from_secs(5);
/// A page must send `Register` this soon after connecting.
const REGISTER_TIMEOUT: Duration = Duration::from_secs(5);
/// How often the actor checks per-action deadlines (state.rs `DEADLINE_*`).
const DEADLINE_TICK: Duration = Duration::from_millis(250);

/// Events for the engine's supervisor (renderer kills, injected faults).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusEvent {
    /// A superseded incarnation tried to register: kill that renderer if it is alive (§2.14).
    KillIncarnation { channel: String, inc: u64 },
}

enum Outbound {
    Down(Arc<str>),
    Close(u16, String),
}

enum Msg {
    Command(
        Command,
        crate::recovery::ResolvedDeclaration,
        Option<LoadOrigin>,
        oneshot::Sender<Result<(Dispatched, oneshot::Receiver<PageResult>), CmdError>>,
    ),
    Register {
        conn: ConnId,
        loopback: bool,
        reg: Register,
        tx: mpsc::Sender<Outbound>,
        reply: oneshot::Sender<bool>,
    },
    Up(ConnId, HostUp),
    Gone(ConnId),
    NewIncarnation(String, oneshot::Sender<u64>),
    RemoveIncarnation(u64),
    Promote(u64),
    Checkpoint(String),
    Quarantine(u64, oneshot::Sender<Option<state::Quarantined>>),
    SlotClock(Option<crate::time::SlotClock>),
    Format(noplayout_proto::Format, oneshot::Sender<()>),
    Inspect(oneshot::Sender<ChannelView>),
    TrackOnAir(oneshot::Sender<()>),
    /// The journal file follows the open show (ADR 0122 §4).
    SetOnAirLog(Option<onair::OnAirLog>, oneshot::Sender<()>),
    /// Cold-start restore accepted (ADR 0122 §5): rebuild from the journal's live instances.
    Seed(
        Vec<(
            onair::RestoredInstance,
            crate::recovery::ResolvedDeclaration,
        )>,
        oneshot::Sender<usize>,
    ),
    Stop(oneshot::Sender<()>),
}

/// Health/test view of a channel.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelView {
    pub last_seq: u64,
    /// The newest seq dispatched at least `STANDBY_APPLY_GRACE` ago: what a live standby must
    /// have applied to be eligible (§2.13.3a).
    pub settled_seq: u64,
    /// Seqs a live standby may still have outstanding without being behind (ADR 0079): pending
    /// with no authoritative result, or committed less than `STANDBY_APPLY_GRACE` ago.
    pub in_flight: Vec<u64>,
    pub active_inc: Option<u64>,
    pub barrier: u64,
    pub instances: Vec<InstanceView>,
    pub pages: Vec<state::PageView>,
    pub counters: Counters,
}

/// Handle to one channel's actor. Cheap to clone.
#[derive(Clone, Debug)]
pub struct ChannelHandle {
    tx: mpsc::Sender<Msg>,
    library: Option<crate::library::Library>,
}

#[derive(Debug, thiserror::Error)]
pub enum BusError {
    #[error("{0}")]
    Command(#[from] CmdError),
    #[error("the channel actor stopped")]
    Stopped,
}

impl ChannelHandle {
    async fn ask<T>(&self, f: impl FnOnce(oneshot::Sender<T>) -> Msg) -> Result<T, BusError> {
        let (tx, rx) = oneshot::channel();
        self.tx.send(f(tx)).await.map_err(|_| BusError::Stopped)?;
        rx.await.map_err(|_| BusError::Stopped)
    }

    /// Dispatch a command. Returns the dispatch identity and a receiver for the authoritative
    /// page's result, delivered as soon as it arrives (§2.14; state commit stays seq-ordered).
    pub async fn command(
        &self,
        cmd: Command,
    ) -> Result<(Dispatched, oneshot::Receiver<PageResult>), BusError> {
        self.command_from(cmd, None).await
    }

    /// [`Self::command`] with the rundown item a `Load` came from, journalled with it.
    pub async fn command_from(
        &self,
        cmd: Command,
        origin: Option<LoadOrigin>,
    ) -> Result<(Dispatched, oneshot::Receiver<PageResult>), BusError> {
        let declaration =
            if let (Command::Load { graphic_url, .. }, Some(library)) = (&cmd, &self.library) {
                let library = library.clone();
                let url = graphic_url.clone();
                tokio::task::spawn_blocking(move || library.resolve_recovery(&url))
                    .await
                    .map_err(|e| CmdError::Recovery(e.to_string()))?
                    .map_err(|e| CmdError::Recovery(e.to_string()))?
            } else {
                Default::default()
            };
        Ok(self
            .ask(|r| Msg::Command(cmd, declaration, origin, r))
            .await??)
    }

    pub async fn new_incarnation(&self, token: String) -> Result<u64, BusError> {
        self.ask(|r| Msg::NewIncarnation(token, r)).await
    }
    pub async fn remove_incarnation(&self, inc: u64) {
        let _ = self.tx.send(Msg::RemoveIncarnation(inc)).await;
    }
    pub async fn promote(&self, inc: u64) {
        let _ = self.tx.send(Msg::Promote(inc)).await;
    }
    pub async fn request_checkpoint(&self, instance_id: String) {
        let _ = self.tx.send(Msg::Checkpoint(instance_id)).await;
    }
    /// K3b: quarantine the live action `seq` that froze every replica (§2.13.3).
    pub async fn quarantine(&self, seq: u64) -> Option<state::Quarantined> {
        self.ask(|r| Msg::Quarantine(seq, r)).await.ok().flatten()
    }
    /// The channel's output clock, so every action's `ts` carries `slot` (§4.3); `None`
    /// while no output process is up.
    pub async fn set_slot_clock(&self, clock: Option<crate::time::SlotClock>) {
        let _ = self.tx.send(Msg::SlotClock(clock)).await;
    }
    /// Rebind future and retained loads before channel children start (ADR 0141).
    pub(crate) async fn set_format(&self, format: noplayout_proto::Format) -> Result<(), BusError> {
        self.ask(|r| Msg::Format(format, r)).await
    }
    pub async fn inspect(&self) -> Result<ChannelView, BusError> {
        self.ask(Msg::Inspect).await
    }
    pub(crate) async fn track_onair(&self) -> Result<(), BusError> {
        self.ask(Msg::TrackOnAir).await
    }

    /// Seed the channel from its journal's live instances (cold-start restore accepted, ADR
    /// 0122 §5). Recovery metadata comes from the engine's Library, as for a `Load`. Returns how
    /// many instances the channel now holds from the seed.
    pub async fn seed(&self, instances: Vec<onair::RestoredInstance>) -> Result<usize, BusError> {
        let mut seeded = Vec::with_capacity(instances.len());
        for i in instances {
            let declaration = if let Some(library) = &self.library {
                let library = library.clone();
                let url = i.graphic_url.clone();
                tokio::task::spawn_blocking(move || library.resolve_recovery(&url))
                    .await
                    .map_err(|e| CmdError::Recovery(e.to_string()))?
                    .map_err(|e| CmdError::Recovery(e.to_string()))?
            } else {
                Default::default()
            };
            seeded.push((i, declaration));
        }
        self.ask(|r| Msg::Seed(seeded, r)).await
    }
}

/// All channels of the engine.
#[derive(Clone, Debug)]
pub struct HostBus {
    counts: watch::Sender<BTreeMap<String, usize>>,
    /// Every channel's [`LayersView`], republished by its actor on each committed change.
    layers: watch::Sender<BTreeMap<String, LayersView>>,
    channels: Arc<RwLock<HashMap<String, ChannelHandle>>>,
    next_conn: Arc<AtomicU64>,
    time: TimeSource,
    /// The current journal; a channel added later starts with it (ADR 0122 §4).
    onair: Arc<RwLock<Option<onair::OnAirLog>>>,
    events: Option<mpsc::UnboundedSender<BusEvent>>,
    library: Option<crate::library::Library>,
}

impl HostBus {
    /// Start one actor per channel. `onair` receives journal records; `events` supervisor events.
    pub fn start(
        channels: &[&str],
        time: TimeSource,
        onair: Option<onair::OnAirLog>,
        events: Option<mpsc::UnboundedSender<BusEvent>>,
    ) -> Self {
        Self::start_with_library(channels, time, onair, events, None)
    }

    pub fn start_with_library(
        channels: &[&str],
        time: TimeSource,
        onair: Option<onair::OnAirLog>,
        events: Option<mpsc::UnboundedSender<BusEvent>>,
        library: Option<crate::library::Library>,
    ) -> Self {
        Self::start_with_format(
            channels,
            time,
            onair,
            events,
            library,
            noplayout_proto::Format::HD1080P5994,
        )
    }

    /// [`Self::start_with_library`] for channels rendering `format` (the engine's channel
    /// format, ADR 0111): each page's `load` carries it as `renderCharacteristics` (D-050).
    pub fn start_with_format(
        channels: &[&str],
        time: TimeSource,
        onair: Option<onair::OnAirLog>,
        events: Option<mpsc::UnboundedSender<BusEvent>>,
        library: Option<crate::library::Library>,
        format: noplayout_proto::Format,
    ) -> Self {
        let bus = Self {
            counts: watch::channel(BTreeMap::new()).0,
            layers: watch::channel(BTreeMap::new()).0,
            channels: Arc::new(RwLock::new(HashMap::new())),
            next_conn: Arc::new(AtomicU64::new(1)),
            time,
            onair: Arc::new(RwLock::new(onair)),
            events,
            library,
        };
        for ch in channels {
            bus.add_channel_with_format(ch, format);
        }
        bus
    }

    /// Add one channel actor. Existing state is never replaced.
    pub fn add_channel(&self, id: &str) -> bool {
        self.add_channel_with_format(id, noplayout_proto::Format::HD1080P5994)
    }

    /// Add an actor with the channel's resolved format (ADR 0111 / 0138).
    pub fn add_channel_with_format(&self, id: &str, format: noplayout_proto::Format) -> bool {
        let mut map = self.channels.write().unwrap_or_else(|p| p.into_inner());
        if map.contains_key(id) {
            return false;
        }
        let (tx, rx) = mpsc::channel(1024);
        self.track_onair(id, Some(0));
        let onair = self.onair.read().unwrap_or_else(|p| p.into_inner()).clone();
        let state = ChannelState::with_format(id, self.time.clone(), &format);
        self.layers.send_modify(|m| {
            m.insert(id.to_owned(), state.layers_view());
        });
        tokio::spawn(
            Actor {
                counts: self.counts.clone(),
                layers: self.layers.clone(),
                state,
                pages: HashMap::new(),
                waiters: HashMap::new(),
                onair,
                events: self.events.clone(),
            }
            .run(rx),
        );
        map.insert(
            id.to_owned(),
            ChannelHandle {
                tx,
                library: self.library.clone(),
            },
        );
        true
    }

    /// Unpublish the route and stop the actor, even if callers retained handles.
    pub async fn remove_channel(&self, id: &str) -> bool {
        self.track_onair(id, None);
        let handle = self
            .channels
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
        let Some(handle) = handle else {
            return false;
        };
        let _ = handle.ask(Msg::Stop).await;
        true
    }

    pub(crate) fn onair_watch(&self) -> watch::Receiver<BTreeMap<String, usize>> {
        self.counts.subscribe()
    }

    /// Every channel's [`LayersView`] (ADR 0123 §13): republished on each committed change,
    /// per page message or command, never per frame. A removed channel leaves the map.
    pub fn layers_watch(&self) -> watch::Receiver<BTreeMap<String, LayersView>> {
        self.layers.subscribe()
    }

    /// Point every channel actor (and every channel added later) at `log`, the open show's
    /// journal (ADR 0122 §4). Applied through each actor's mailbox, so records already queued
    /// land in the file they belong to. The caller guarantees empty air across a swap.
    pub async fn set_onair_log(&self, log: Option<onair::OnAirLog>) {
        *self.onair.write().unwrap_or_else(|p| p.into_inner()) = log.clone();
        let handles: Vec<ChannelHandle> = self
            .channels
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .cloned()
            .collect();
        for h in handles {
            let _ = h.ask(|r| Msg::SetOnAirLog(log.clone(), r)).await;
        }
    }

    /// Removed-but-held actors keep their journal, not a running-channel count.
    pub(crate) fn track_onair(&self, id: &str, count: Option<usize>) {
        self.counts.send_modify(|counts| {
            if let Some(count) = count {
                counts.insert(id.into(), count);
            } else {
                counts.remove(id);
            }
        });
    }

    pub fn channel(&self, ch: &str) -> Option<ChannelHandle> {
        self.channels
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .get(ch)
            .cloned()
    }

    /// Serve one page socket: `Register` first, then up messages until it closes.
    pub async fn serve_socket(self, channel: String, peer: SocketAddr, mut socket: WebSocket) {
        let first = tokio::time::timeout(REGISTER_TIMEOUT, socket.recv()).await;
        let reg = match first {
            Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<HostUp>(t.as_str()) {
                Ok(HostUp::Register(r)) => r,
                _ => return close_socket(socket, close::BAD_REGISTER, "expected Register").await,
            },
            _ => return close_socket(socket, close::BAD_REGISTER, "expected Register").await,
        };
        let Some(handle) = self.channel(&channel) else {
            return close_socket(socket, close::NO_CHANNEL, "unknown channel").await;
        };
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::channel(PAGE_QUEUE);
        let (reply, accepted) = oneshot::channel();
        let msg = Msg::Register {
            conn,
            loopback: peer.ip().is_loopback(),
            reg,
            tx,
            reply,
        };
        if handle.tx.send(msg).await.is_err() || !accepted.await.unwrap_or(false) {
            // The actor queued the close frame on `tx`; deliver it.
            if let Some(Outbound::Close(code, why)) = rx.recv().await {
                tracing::info!(%peer, code, "host registration refused: {why}");
                return close_socket(socket, code, &why).await;
            }
            return;
        }
        loop {
            tokio::select! {
                out = rx.recv() => match out {
                    Some(Outbound::Down(text)) => {
                        if socket.send(Message::Text(text.as_ref().into())).await.is_err() { break; }
                    }
                    Some(Outbound::Close(code, why)) => { close_socket(socket, code, &why).await; break; }
                    None => break,
                },
                inbound = socket.recv() => match inbound {
                    Some(Ok(Message::Text(t))) => match serde_json::from_str::<HostUp>(t.as_str()) {
                        Ok(m) => { if handle.tx.send(Msg::Up(conn, m)).await.is_err() { break; } }
                        Err(e) => tracing::debug!(conn, "unparseable page message: {e}"),
                    },
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                },
            }
        }
        let _ = handle.tx.send(Msg::Gone(conn)).await;
    }
}

#[cfg(test)]
impl HostBus {
    /// Register an in-process page on `channel`, as `serve_socket` would from a WebSocket:
    /// tests drive a fake graphic page without a socket. `Err(code)` is the refusal's close code.
    pub(crate) async fn attach_page(
        &self,
        channel: &str,
        loopback: bool,
        reg: Register,
    ) -> Result<PageLink, u16> {
        let handle = self.channel(channel).ok_or(close::NO_CHANNEL)?;
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::channel(PAGE_QUEUE);
        let (reply, accepted) = oneshot::channel();
        let msg = Msg::Register {
            conn,
            loopback,
            reg,
            tx,
            reply,
        };
        if handle.tx.send(msg).await.is_err() {
            return Err(close::NO_CHANNEL);
        }
        if !accepted.await.unwrap_or(false) {
            return Err(match rx.recv().await {
                Some(Outbound::Close(code, _)) => code,
                _ => close::NO_CHANNEL,
            });
        }
        Ok(PageLink { conn, rx, handle })
    }
}

/// A test page's end of the host protocol (see [`HostBus::attach_page`]).
#[cfg(test)]
pub(crate) struct PageLink {
    conn: ConnId,
    rx: mpsc::Receiver<Outbound>,
    handle: ChannelHandle,
}

#[cfg(test)]
impl PageLink {
    /// The next engine → page message; `Err(code)` when the actor closed the page; `None`
    /// when the actor is gone.
    pub(crate) async fn recv(&mut self) -> Option<Result<HostDown, u16>> {
        match self.rx.recv().await? {
            Outbound::Down(text) => {
                Some(serde_json::from_str::<HostDown>(&text).map_err(|_| close::BAD_REGISTER))
            }
            Outbound::Close(code, _) => Some(Err(code)),
        }
    }
    pub(crate) async fn send(&self, msg: HostUp) {
        let _ = self.handle.tx.send(Msg::Up(self.conn, msg)).await;
    }
    pub(crate) async fn gone(self) {
        let _ = self.handle.tx.send(Msg::Gone(self.conn)).await;
    }
}

async fn close_socket(mut socket: WebSocket, code: u16, reason: &str) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await;
}

struct Actor {
    counts: watch::Sender<BTreeMap<String, usize>>,
    layers: watch::Sender<BTreeMap<String, LayersView>>,
    state: ChannelState,
    pages: HashMap<ConnId, mpsc::Sender<Outbound>>,
    waiters: HashMap<u64, oneshot::Sender<PageResult>>,
    onair: Option<onair::OnAirLog>,
    events: Option<mpsc::UnboundedSender<BusEvent>>,
}

impl Actor {
    async fn run(mut self, mut rx: mpsc::Receiver<Msg>) {
        let mut sync = tokio::time::interval(TIME_SYNC);
        sync.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut deadlines = tokio::time::interval(DEADLINE_TICK);
        deadlines.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(Msg::Stop(reply)) => {
                        for (_, page) in self.pages.drain() {
                            let _ = page.try_send(Outbound::Close(close::NO_CHANNEL, "unknown channel".into()));
                        }
                        let channel = self.state.channel().to_owned();
                        self.layers.send_modify(|m| {
                            m.remove(&channel);
                        });
                        let _ = reply.send(());
                        break;
                    }
                    Some(m) => self.handle(m),
                    None => break,
                },
                _ = sync.tick() => { let out = self.state.time_sync(); self.apply(out); }
                _ = deadlines.tick() => {
                    let now = std::time::Instant::now();
                    let out = self.state.expire(now);
                    self.apply(out);
                    // ADR 0149 §2: periodic checkpoint requests ride the same tick; they never hold an action.
                    let out = self.state.schedule_checkpoints(now);
                    self.apply(out);
                }
            }
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Command(cmd, declaration, origin, reply) => {
                match self.state.dispatch_from(cmd, declaration, origin) {
                    Ok((d, out)) => {
                        let (tx, rx) = oneshot::channel();
                        self.waiters.insert(d.seq, tx);
                        self.apply(out);
                        let _ = reply.send(Ok((d, rx)));
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Msg::Register {
                conn,
                loopback,
                reg,
                tx,
                reply,
            } => match self.state.register(conn, loopback, &reg) {
                Ok(snapshot) => {
                    self.pages.insert(conn, tx);
                    // Snapshot at S and subscription from S + 1 happen in this one step; a
                    // late authoritative page then gets its backlog live (§2.14, ADR 0062).
                    self.send(conn, &HostDown::Snapshot(Box::new(snapshot)));
                    let out = self.state.flush_backlog(conn);
                    self.apply(out);
                    let _ = reply.send(true);
                }
                Err((code, why)) => {
                    if code == close::SUPERSEDED
                        && let (Some(inc), Some(ev)) =
                            (self.state.superseded_kill(&reg), &self.events)
                    {
                        let _ = ev.send(BusEvent::KillIncarnation {
                            channel: self.state.channel().to_string(),
                            inc,
                        });
                    }
                    let _ = tx.try_send(Outbound::Close(code, why));
                    let _ = reply.send(false);
                }
            },
            Msg::Up(conn, m) => {
                let out = self.state.page(conn, m);
                self.apply(out);
            }
            Msg::Gone(conn) => {
                self.pages.remove(&conn);
                self.state.unregister(conn);
            }
            Msg::NewIncarnation(token, reply) => {
                let _ = reply.send(self.state.new_incarnation(token));
            }
            Msg::RemoveIncarnation(inc) => {
                let out = self.state.remove_incarnation(inc);
                self.apply(out);
            }
            Msg::Promote(inc) => {
                let out = self.state.promote(inc);
                self.apply(out);
            }
            Msg::Checkpoint(id) => {
                let out = self.state.request_checkpoint(&id);
                self.apply(out);
            }
            Msg::Quarantine(seq, reply) => {
                let (q, out) = self.state.quarantine(seq);
                self.apply(out);
                let _ = reply.send(q);
            }
            Msg::Stop(_) => unreachable!("handled by actor loop"),
            Msg::TrackOnAir(reply) => {
                self.counts.send_modify(|counts| {
                    counts.insert(self.state.channel().into(), self.state.onair_count());
                });
                let view = self.state.layers_view();
                self.layers.send_modify(|m| {
                    m.insert(self.state.channel().into(), view);
                });
                let _ = reply.send(());
            }
            Msg::SlotClock(c) => self.state.set_slot_clock(c),
            Msg::Format(format, reply) => {
                let out = self.state.set_format(&format);
                self.apply(out);
                let _ = reply.send(());
            }
            Msg::SetOnAirLog(log, reply) => {
                self.onair = log;
                let _ = reply.send(());
            }
            Msg::Seed(instances, reply) => {
                let out = self.state.seed(instances);
                self.apply(out);
                let _ = reply.send(self.state.instances().len());
            }
            Msg::Inspect(reply) => {
                let now = std::time::Instant::now();
                let _ = reply.send(ChannelView {
                    last_seq: self.state.last_seq(),
                    settled_seq: self.state.settled_seq(now),
                    in_flight: self.state.in_flight(now),
                    active_inc: self.state.active_inc(),
                    barrier: self.state.barrier(),
                    instances: self.state.instances(),
                    pages: self.state.pages(),
                    counters: self.state.counters.clone(),
                });
            }
        }
    }

    fn send(&mut self, conn: ConnId, msg: &HostDown) {
        let Ok(text) = encode_page_message(msg) else {
            return;
        };
        self.send_text(conn, text.into());
    }

    fn send_text(&mut self, conn: ConnId, text: Arc<str>) {
        let Some(tx) = self.pages.get(&conn) else {
            return;
        };
        if tx.try_send(Outbound::Down(text)).is_err() {
            // Too far behind (or gone): close; the page re-registers and resyncs by snapshot.
            if let Some(tx) = self.pages.remove(&conn) {
                let _ = tx.try_send(Outbound::Close(close::TOO_SLOW, "page fell behind".into()));
            }
            self.state.unregister(conn);
        }
    }

    fn apply(&mut self, out: Out) {
        // Publish before command/result replies, without polling or runtime re-entry.
        let count = self.state.onair_count();
        self.counts.send_if_modified(|counts| {
            if let Some(old) = counts.get_mut(self.state.channel())
                && *old != count
            {
                *old = count;
                true
            } else {
                false
            }
        });
        // The playout mirror (ADR 0123 §13): same point, same cadence, only when it changed.
        let view = self.state.layers_view();
        self.layers
            .send_if_modified(|m| match m.get_mut(self.state.channel()) {
                Some(old) if *old == view => false,
                Some(old) => {
                    *old = view;
                    true
                }
                None => {
                    m.insert(self.state.channel().to_owned(), view);
                    true
                }
            });
        if let Some(log) = &self.onair {
            for r in out.log {
                log.append(r);
            }
        }
        // Serialize each distinct message once (an Action fans out to every page).
        let mut last: Option<(&HostDown, Arc<str>)> = None;
        for (conn, msg) in &out.sends {
            let text = match &last {
                Some((p, t)) if *p == msg => t.clone(),
                _ => match encode_page_message(msg) {
                    Ok(t) => {
                        let t: Arc<str> = t.into();
                        last = Some((msg, t.clone()));
                        t
                    }
                    Err(_) => continue,
                },
            };
            self.send_text(*conn, text);
        }
        for (conn, code, why) in out.close {
            if let Some(tx) = self.pages.remove(&conn) {
                let _ = tx.try_send(Outbound::Close(code, why));
            }
        }
        for r in out.results {
            if let Some(w) = self.waiters.remove(&r.seq) {
                let _ = w.send(r);
            }
        }
        for inc in out.kill {
            if let Some(ev) = &self.events {
                let _ = ev.send(BusEvent::KillIncarnation {
                    channel: self.state.channel().to_string(),
                    inc,
                });
            }
        }
        // Waiters whose instance went away never get a result; drop them (callers time out).
        self.waiters.retain(|_, w| !w.is_closed());
    }
}
