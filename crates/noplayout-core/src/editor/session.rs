//! The private editor session (ADR 0145 §11, ADR 0156 §11): the engine's end of the editor
//! page's socket at `/ws/editor/{session}`. One session per preview lease, named by the lease
//! id; the page is R's `web/host/editor.ts`, and the message types here mirror
//! `web/host/editor-protocol.ts` exactly (the shared fixture under
//! `fixtures/designed/contracts/editor-session/` is tested on both sides).
//!
//! This is NOT the channel host bus: a page here registers against the lease's `page_inc` /
//! `page_token` exactly as a program page does against its renderer incarnation, but its
//! Results, Beats and observations affect only this session and Health; nothing here touches
//! a channel's journal, program authority or the timing path.
use crate::hostbus::wire::{Action, HostDown, HostUp, Method, PageResult, Register, Role, close};
use crate::time::TimeSource;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use serde_json::Value;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};

/// The editor session's own wire types; `web/host/editor-protocol.ts` is the TypeScript side.
pub mod wire {
    use super::{HostDown, HostUp};
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    /// `EditorTarget & { kind, … }` in TS: the instance the command is for and its request id.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct EditorCommand {
        pub instance_id: String,
        pub generation: u64,
        pub request_id: String,
        #[serde(flatten)]
        pub kind: CommandKind,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(
        tag = "kind",
        rename_all = "camelCase",
        rename_all_fields = "camelCase"
    )]
    pub enum CommandKind {
        Seek {
            segment_id: String,
            time_ms: f64,
        },
        Play {
            segment_id: String,
        },
        Pause,
        Loop {
            enabled: bool,
        },
        SetData {
            data: Value,
        },
        /// D4.2: private eye filtering, identified by the draft it was issued against.
        SetPresentation {
            lease_id: String,
            document_revision: u64,
            edit_sequence: u64,
            draft_hash: String,
            hidden_element_ids: Vec<String>,
        },
        /// CR1: private capture rollback resumes the current canonical editor seek.
        Resume,
    }

    /// `{ type: 'EditorCommand', command }`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", rename = "EditorCommand")]
    pub struct CommandEnvelope {
        pub command: EditorCommand,
    }

    /// Engine → editor page: the host protocol plus editor commands.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(untagged)]
    pub enum EditorDown {
        Command(CommandEnvelope),
        Host(HostDown),
        #[cfg(noplayout_m5_identity)]
        Identity(IdentityEnvelope),
    }

    /// A passive copy of the retained session identity, never a command or a new counter.
    #[cfg(noplayout_m5_identity)]
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", rename = "EditorIdentity", rename_all = "camelCase")]
    pub struct IdentityEnvelope {
        pub instance_id: String,
        pub generation: u64,
        pub action: Option<u32>,
    }

    /// The runtime's editor observation (`web/designed/editor-hook.ts`).
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct EditorObservation {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub segment_id: Option<String>,
        pub time_ms: f64,
        pub paused: bool,
        #[serde(rename = "loop")]
        pub looping: bool,
    }

    /// Sent after the command applied and the next animation frame ran.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", rename = "EditorCommandResult", rename_all = "camelCase")]
    pub struct EditorCommandResult {
        pub request_id: String,
        pub instance_id: String,
        pub generation: u64,
        pub status_code: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub status_message: Option<String>,
        pub painted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub observation: Option<EditorObservation>,
    }

    /// `{ type: 'EditorObservation', instanceId, generation, …observation }`.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", rename = "EditorObservation", rename_all = "camelCase")]
    pub struct ObservationEnvelope {
        pub instance_id: String,
        pub generation: u64,
        #[serde(flatten)]
        pub observation: EditorObservation,
    }

    /// Editor page → engine.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(untagged)]
    pub enum EditorUp {
        CommandResult(EditorCommandResult),
        Observation(ObservationEnvelope),
        Host(HostUp),
    }
}

use wire::{CommandEnvelope, EditorCommand, EditorCommandResult, EditorDown, EditorUp};
pub(crate) type ActionReply = oneshot::Receiver<Result<PageResult, SessionError>>;

/// Outbound frames queued for the page's socket task.
enum Outbound {
    Text(Arc<str>),
    Close(u16, String),
}

const PAGE_QUEUE: usize = 1024;
const REGISTER_TIMEOUT: Duration = Duration::from_secs(5);
/// PLAN §4.3's cadence, independent of the channel host bus.
const PRIVATE_TIME_SYNC: Duration = Duration::from_secs(5);

fn private_sync_interval() -> tokio::time::Interval {
    let mut interval = tokio::time::interval_at(
        tokio::time::Instant::now() + PRIVATE_TIME_SYNC,
        PRIVATE_TIME_SYNC,
    );
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval
}
/// The page answers a command after its next animation frame; well under this at 10 fps.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
/// Close code for a page whose lease ended (the session closed under it).
pub const SESSION_ENDED: u16 = close::SUPERSEDED;

/// Something an observation listener receives: the page's instance and its observation.
pub type Observation = wire::ObservationEnvelope;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// No session by that name (the lease ended or never existed).
    NoSession,
    /// The session exists but no page has registered (or it went away).
    NoPage,
    /// The page did not answer within [`COMMAND_TIMEOUT`].
    Timeout,
    /// The page's socket closed while the command was outstanding.
    PageGone,
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SessionError::NoSession => "no editor session",
            SessionError::NoPage => "the editor page is not connected",
            SessionError::Timeout => "the editor page did not answer in time",
            SessionError::PageGone => "the editor page went away",
        })
    }
}

struct Page {
    conn: u64,
    tx: mpsc::Sender<Outbound>,
}

struct Session {
    page_inc: u64,
    page_token: String,
    page: Option<Page>,
    /// Host-protocol sequence for `Action`s this session issued.
    seq: u64,
    #[cfg(any(test, noplayout_m5_identity))]
    identity: crate::m5_identity::applied::PrivateIdentity,
    pending_commands: HashMap<String, oneshot::Sender<Result<EditorCommandResult, SessionError>>>,
    pending_actions: HashMap<u64, oneshot::Sender<Result<PageResult, SessionError>>>,
    observations: broadcast::Sender<Observation>,
    /// The page's last reported errors (`PageError`), newest last, at most 8.
    errors: Vec<String>,
    /// Registrations refused for this session, for Health/diagnostics.
    refused: u32,
    diagnostics: SessionDiagnostics,
}

impl Session {
    fn fail_pending(&mut self, why: SessionError) {
        #[cfg(any(test, noplayout_m5_identity))]
        self.identity.cancel_pending();
        for (_, tx) in self.pending_commands.drain() {
            let _ = tx.send(Err(why.clone()));
        }
        for (_, tx) in self.pending_actions.drain() {
            let _ = tx.send(Err(why.clone()));
        }
    }
}

/// A session's diagnostics (Health's editor block, ADR 0145 §12).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionInfo {
    pub page_connected: bool,
    pub refused_registrations: u32,
    pub page_errors: Vec<String>,
}

/// Read-only in-process diagnostics, not a new HTTP/wire contract. One latest sample and
/// one high-water value per connected page; no beat history, credentials or recovery effects.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SessionDiagnostics {
    pub last_beat: Option<PageBeat>,
    pub peak_lag_ms: f64,
    pub sync_sent: u64,
    pub last_sync: Option<crate::time::Ts>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PageBeat {
    pub n: u64,
    pub raf_count: u64,
    pub lag_ms: f64,
    pub last_applied_seq: u64,
    /// Engine receipt time, not a substitute for the page's reported lag.
    pub received_at: crate::time::Ts,
}

/// All editor sessions of this engine. Cheap to clone; one per preview supervisor.
#[derive(Clone)]
pub struct SessionBus {
    sessions: Arc<Mutex<HashMap<String, Session>>>,
    time: TimeSource,
    next_conn: Arc<AtomicU64>,
}

impl std::fmt::Debug for SessionBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionBus")
    }
}

impl Default for SessionBus {
    fn default() -> Self {
        Self::new(TimeSource::new())
    }
}

impl SessionBus {
    pub fn new(time: TimeSource) -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            time,
            next_conn: Arc::new(AtomicU64::new(1)),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.sessions.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Open the session for a lease: the page launched for it registers with `page_inc` and
    /// `page_token` (injected by the renderer after load, never in the URL). Replaces any
    /// earlier session of the same name, closing its page.
    pub fn open(&self, session: &str, page_inc: u64, page_token: String) {
        let (observations, _) = broadcast::channel(64);
        let mut old = self.lock().insert(
            session.to_owned(),
            Session {
                page_inc,
                page_token,
                page: None,
                seq: 0,
                #[cfg(any(test, noplayout_m5_identity))]
                identity: Default::default(),
                pending_commands: HashMap::new(),
                pending_actions: HashMap::new(),
                observations,
                errors: Vec::new(),
                refused: 0,
                diagnostics: SessionDiagnostics::default(),
            },
        );
        if let Some(s) = old.as_mut() {
            Self::end(s);
        }
    }

    /// Close the session: the page's socket gets [`SESSION_ENDED`], outstanding commands fail.
    pub fn close(&self, session: &str) {
        if let Some(mut s) = self.lock().remove(session) {
            Self::end(&mut s);
        }
    }

    fn end(s: &mut Session) {
        s.fail_pending(SessionError::PageGone);
        if let Some(page) = s.page.take() {
            let _ = page.tx.try_send(Outbound::Close(
                SESSION_ENDED,
                "editor session ended".into(),
            ));
        }
    }

    pub fn exists(&self, session: &str) -> bool {
        self.lock().contains_key(session)
    }

    #[cfg(noplayout_m5_identity)]
    pub fn m5_identity_action(&self, session: &str) -> Option<u32> {
        self.lock().get(session).and_then(|s| s.identity.current())
    }

    pub fn info(&self, session: &str) -> Option<SessionInfo> {
        self.lock().get(session).map(|s| SessionInfo {
            page_connected: s.page.is_some(),
            refused_registrations: s.refused,
            page_errors: s.errors.clone(),
        })
    }

    /// R's private-page observation seam. Fixed-size snapshot, no commands or credentials.
    /// Reset on accepted reconnection. The public Health/session contracts are unchanged.
    pub fn diagnostics(&self, session: &str) -> Option<SessionDiagnostics> {
        self.lock().get(session).map(|s| s.diagnostics.clone())
    }

    fn sync_sent(&self, session: &str, conn: u64, stamp: crate::time::Ts) {
        if let Some(s) = self.lock().get_mut(session)
            && s.page.as_ref().is_some_and(|p| p.conn == conn)
        {
            s.diagnostics.sync_sent = s.diagnostics.sync_sent.saturating_add(1);
            s.diagnostics.last_sync = Some(stamp);
        }
    }

    /// Observations the page sends (seek/play/pause state); `None` without a session.
    pub fn observations(&self, session: &str) -> Option<broadcast::Receiver<Observation>> {
        self.lock().get(session).map(|s| s.observations.subscribe())
    }

    /// Register a page on `session` (the first frame of its socket). Rules as the program page
    /// (hostbus `register`): the channel is the session name, the role is `editor`, the peer is
    /// loopback, `inc`/`token` match the lease's, and one page at a time. On success the page
    /// gets its outbound queue and the empty `Snapshot` to start from.
    fn register(
        &self,
        session: &str,
        loopback: bool,
        reg: &Register,
    ) -> Result<(u64, mpsc::Receiver<Outbound>), (u16, String)> {
        let mut sessions = self.lock();
        let Some(s) = sessions.get_mut(session) else {
            return Err((close::NO_CHANNEL, "unknown editor session".into()));
        };
        let refuse = |s: &mut Session, code: u16, why: &str| {
            s.refused += 1;
            Err((code, why.to_owned()))
        };
        if reg.channel != session {
            return refuse(s, close::BAD_REGISTER, "Register names another session");
        }
        if reg.role != Role::Editor {
            return refuse(
                s,
                close::BAD_REGISTER,
                "editor session requires role editor",
            );
        }
        if !loopback {
            return refuse(s, close::FORBIDDEN, "editor page requires loopback");
        }
        let (Some(inc), Some(token)) = (reg.inc, reg.token.as_deref()) else {
            return refuse(s, close::FORBIDDEN, "editor page requires a launch token");
        };
        if inc < s.page_inc {
            return refuse(s, close::SUPERSEDED, "superseded");
        }
        if inc != s.page_inc || !crate::hostbus::state::token_eq(&s.page_token, token) {
            return refuse(s, close::FORBIDDEN, "bad launch token");
        }
        if s.page.is_some() {
            return refuse(s, close::FORBIDDEN, "editor page already registered");
        }
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel(PAGE_QUEUE);
        let snapshot = HostDown::Snapshot(Box::new(crate::hostbus::wire::Snapshot {
            revision: 0,
            last_seq: s.seq,
            server_now: self.time.now(),
            layers: Vec::new(),
            cued: None,
            flags: Vec::new(),
        }));
        let text = serde_json::to_string(&EditorDown::Host(snapshot)).expect("serialises");
        let _ = tx.try_send(Outbound::Text(text.into()));
        s.page = Some(Page { conn, tx });
        s.diagnostics = SessionDiagnostics::default();
        #[cfg(any(test, noplayout_m5_identity))]
        {
            s.identity = Default::default();
        }
        Ok((conn, rx))
    }

    /// A frame from the page: results answer outstanding commands/actions, observations fan
    /// out, page errors are kept for Health and Beats update bounded read-only diagnostics.
    fn on_up(&self, session: &str, conn: u64, up: EditorUp) {
        let mut sessions = self.lock();
        let Some(s) = sessions.get_mut(session) else {
            return;
        };
        if s.page.as_ref().is_none_or(|p| p.conn != conn) {
            return;
        }
        match up {
            EditorUp::CommandResult(r) => {
                if let Some(tx) = s.pending_commands.remove(&r.request_id) {
                    let _ = tx.send(Ok(r));
                }
            }
            EditorUp::Observation(o) => {
                let _ = s.observations.send(o);
            }
            EditorUp::Host(HostUp::Result(r)) => {
                if let Some(tx) = s.pending_actions.remove(&r.seq) {
                    #[cfg(any(test, noplayout_m5_identity))]
                    {
                        let applied = s.identity.complete(&r);
                        #[cfg(noplayout_m5_identity)]
                        if applied {
                            let _ = Self::queue(
                                s,
                                &EditorDown::Identity(wire::IdentityEnvelope {
                                    instance_id: r.instance_id.clone(),
                                    generation: r.generation,
                                    action: s.identity.current(),
                                }),
                            );
                        }
                        #[cfg(not(noplayout_m5_identity))]
                        let _ = applied;
                    }
                    let _ = tx.send(Ok(r));
                }
            }
            EditorUp::Host(HostUp::PageError { text }) => {
                tracing::warn!(session, "editor page error: {text}");
                if s.errors.len() >= 8 {
                    s.errors.remove(0);
                }
                s.errors.push(text);
            }
            EditorUp::Host(HostUp::Beat {
                n,
                raf_count,
                lag_ms,
                last_applied_seq,
                ..
            }) => {
                if lag_ms.is_finite() && s.diagnostics.last_beat.as_ref().is_none_or(|b| n > b.n) {
                    s.diagnostics.peak_lag_ms = s.diagnostics.peak_lag_ms.max(lag_ms);
                    s.diagnostics.last_beat = Some(PageBeat {
                        n,
                        raf_count,
                        lag_ms,
                        last_applied_seq,
                        received_at: self.time.now(),
                    });
                }
            }
            EditorUp::Host(_) => {}
        }
    }

    /// The page's socket ended: outstanding commands fail, the session stays for the next page.
    fn gone(&self, session: &str, conn: u64) {
        let mut sessions = self.lock();
        let Some(s) = sessions.get_mut(session) else {
            return;
        };
        if s.page.as_ref().is_some_and(|p| p.conn == conn) {
            s.page = None;
            s.fail_pending(SessionError::PageGone);
        }
    }

    fn queue(s: &Session, down: &EditorDown) -> Result<(), SessionError> {
        let page = s.page.as_ref().ok_or(SessionError::NoPage)?;
        #[cfg(noplayout_m5_identity)]
        let text = match down {
            EditorDown::Host(host) => crate::m5_identity::wire::message(host),
            _ => serde_json::to_string(down),
        }
        .expect("serialises");
        #[cfg(not(noplayout_m5_identity))]
        let text = serde_json::to_string(down).expect("serialises");
        page.tx
            .try_send(Outbound::Text(text.into()))
            .map_err(|_| SessionError::PageGone)
    }

    /// Send an editor command and wait for its `EditorCommandResult` (correlated by request id).
    pub async fn command(
        &self,
        session: &str,
        command: EditorCommand,
    ) -> Result<EditorCommandResult, SessionError> {
        let (tx, rx) = oneshot::channel();
        {
            let mut sessions = self.lock();
            let s = sessions.get_mut(session).ok_or(SessionError::NoSession)?;
            let request_id = command.request_id.clone();
            Self::queue(s, &EditorDown::Command(CommandEnvelope { command }))?;
            s.pending_commands.insert(request_id.clone(), tx);
        }
        self.await_reply(session, rx, |s| {
            s.pending_commands.retain(|_, tx| !tx.is_closed());
        })
        .await
    }

    /// Issue a host `Action` (load / dispose / …) for `instance_id`/`generation` with `params`
    /// and wait for the page's `Result`.
    pub async fn action(
        &self,
        session: &str,
        instance_id: &str,
        generation: u64,
        method: Method,
        params: Value,
    ) -> Result<PageResult, SessionError> {
        let (_, rx) = self.begin_action(session, instance_id, generation, method, params)?;
        self.finish_action(session, rx).await
    }

    /// Queue without blocking the actor that serves the draft's asset requests.
    pub(crate) fn begin_action(
        &self,
        session: &str,
        instance_id: &str,
        generation: u64,
        method: Method,
        params: Value,
    ) -> Result<(crate::time::Ts, ActionReply), SessionError> {
        let (tx, rx) = oneshot::channel();
        let stamp;
        {
            let mut sessions = self.lock();
            let s = sessions.get_mut(session).ok_or(SessionError::NoSession)?;
            s.seq += 1;
            stamp = self.time.now();
            let action = Action {
                revision: 0,
                seq: s.seq,
                ts: stamp.clone(),
                instance_id: instance_id.to_owned(),
                generation,
                method,
                params,
            };
            #[cfg(any(test, noplayout_m5_identity))]
            s.identity.queued(&action);
            Self::queue(s, &EditorDown::Host(HostDown::Action(action)))?;
            s.pending_actions.insert(s.seq, tx);
        }
        Ok((stamp, rx))
    }

    pub(crate) async fn finish_action(
        &self,
        session: &str,
        rx: ActionReply,
    ) -> Result<PageResult, SessionError> {
        self.await_reply(session, rx, |s| {
            s.pending_actions.retain(|_, tx| !tx.is_closed());
            #[cfg(any(test, noplayout_m5_identity))]
            s.identity
                .retain_pending(|seq| s.pending_actions.contains_key(seq));
        })
        .await
    }

    async fn await_reply<T>(
        &self,
        session: &str,
        rx: oneshot::Receiver<Result<T, SessionError>>,
        forget: impl FnOnce(&mut Session),
    ) -> Result<T, SessionError> {
        match tokio::time::timeout(COMMAND_TIMEOUT, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(SessionError::PageGone),
            Err(_) => {
                if let Some(s) = self.lock().get_mut(session) {
                    forget(s);
                }
                Err(SessionError::Timeout)
            }
        }
    }

    /// Serve one editor page socket (`/ws/editor/{session}`): the first frame must be a valid
    /// `Register`, then frames flow both ways until either side closes.
    pub async fn serve_socket(self, session: String, peer: SocketAddr, mut socket: WebSocket) {
        let first = tokio::time::timeout(REGISTER_TIMEOUT, socket.recv()).await;
        let reg = match first {
            Ok(Some(Ok(Message::Text(t)))) => match serde_json::from_str::<EditorUp>(t.as_str()) {
                Ok(EditorUp::Host(HostUp::Register(r))) => r,
                _ => return close_socket(socket, close::BAD_REGISTER, "expected Register").await,
            },
            _ => return close_socket(socket, close::BAD_REGISTER, "expected Register").await,
        };
        let (conn, mut rx) = match self.register(&session, peer.ip().is_loopback(), &reg) {
            Ok(ok) => ok,
            Err((code, why)) => {
                tracing::info!(%peer, code, "editor page registration refused: {why}");
                return close_socket(socket, code, &why).await;
            }
        };
        let mut sync = private_sync_interval();
        loop {
            tokio::select! {
                _ = sync.tick() => {
                    // Direct send: no queued sync history or per-session task. Skip, not
                    // Burst, bounds catch-up after a slow socket. No channel timing effect.
                    let stamp = self.time.now();
                    let text = serde_json::to_string(&EditorDown::Host(HostDown::TimeSync {
                        server_now: stamp.clone(),
                    })).expect("serialises");
                    if socket.send(Message::Text(text.into())).await.is_err() { break; }
                    self.sync_sent(&session, conn, stamp);
                }
                out = rx.recv() => match out {
                    Some(Outbound::Text(text)) => {
                        if socket.send(Message::Text(text.as_ref().into())).await.is_err() { break; }
                    }
                    Some(Outbound::Close(code, why)) => { close_socket(socket, code, &why).await; break; }
                    None => break,
                },
                inbound = socket.recv() => match inbound {
                    Some(Ok(Message::Text(t))) => match serde_json::from_str::<EditorUp>(t.as_str()) {
                        Ok(m) => self.on_up(&session, conn, m),
                        Err(e) => tracing::debug!(conn, "unparseable editor page message: {e}"),
                    },
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                },
            }
        }
        self.gone(&session, conn);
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

#[cfg(test)]
impl SessionBus {
    /// Register an in-process page as `serve_socket` would: tests drive a fake editor page.
    pub(crate) fn attach(
        &self,
        session: &str,
        loopback: bool,
        reg: &Register,
    ) -> Result<TestPage, (u16, String)> {
        let (conn, rx) = self.register(session, loopback, reg)?;
        Ok(TestPage {
            conn,
            rx,
            session: session.to_owned(),
            bus: self.clone(),
        })
    }
}

/// A test page's end of the session (see [`SessionBus::attach`]).
#[cfg(test)]
pub(crate) struct TestPage {
    conn: u64,
    rx: mpsc::Receiver<Outbound>,
    session: String,
    bus: SessionBus,
}

#[cfg(test)]
impl TestPage {
    /// The next frame the engine sent, decoded; `Err(code)` for a close frame.
    pub(crate) async fn next(&mut self) -> Result<EditorDown, u16> {
        match self.rx.recv().await {
            Some(Outbound::Text(t)) => Ok(serde_json::from_str(&t).unwrap()),
            Some(Outbound::Close(code, _)) => Err(code),
            None => Err(0),
        }
    }
    pub(crate) fn send(&self, up: EditorUp) {
        self.bus.on_up(&self.session, self.conn, up);
    }
    pub(crate) fn disconnect(self) {
        self.bus.gone(&self.session, self.conn);
    }
}

#[cfg(test)]
mod tests;
