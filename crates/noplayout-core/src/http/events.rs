//! `/ws/events` (PLAN §2.9.2, ADR 0125 §5): JSON frames `{rev, kind, payload}` from the playout
//! service's event stream (`tally`, `playout`, `show`, `restore`, `autosave`), plus `health`
//! (1 Hz, only on change) and `settings` (the store's committed revisions). A client may connect
//! with `?since=<rev>`; unless that is the current revision it first gets one `snapshot` frame,
//! then live events. A lagging subscriber gets a snapshot, never a gap. The same scope/token
//! gate as HTTP applies (the launch token from loopback, ADR 0115).

use super::problem::wording;
use super::{ApiProblem, ApiState};
use crate::playout::Delivery;
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::{
    Message, WebSocket, WebSocketUpgrade, rejection::WebSocketUpgradeRejection,
};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

/// How often health is sampled for the `health` frame.
pub const HEALTH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// Concurrent event sockets per engine (each holds a broadcast receiver and a 1 Hz timer); the
/// next one is refused with a 503 problem before the upgrade (R-E finding 8).
pub const MAX_EVENT_SOCKETS: usize = 32;

/// One of the [`MAX_EVENT_SOCKETS`] slots, released when the socket's task ends; Health's
/// `remote.eventClients` follows it (GAP-H5).
struct SocketSlot(Arc<AtomicUsize>, Arc<crate::health::RemoteStats>);
impl SocketSlot {
    fn take(count: &Arc<AtomicUsize>, remote: Arc<crate::health::RemoteStats>) -> Option<Self> {
        count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_EVENT_SOCKETS).then_some(n + 1)
            })
            .ok()
            .map(|_| {
                remote.event_client_opened();
                Self(count.clone(), remote)
            })
    }
}
impl Drop for SocketSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
        self.1.event_client_closed();
    }
}

/// Tests only: a socket whose upgrade request carries this header waits between the server's
/// subscribe and its snapshot until [`test_stall`] says go, so the lagged and `since` paths
/// can be driven deterministically.
#[cfg(test)]
pub(crate) const TEST_STALL_HEADER: &str = "x-noplayout-test-stall";
#[cfg(test)]
pub(crate) fn test_stall() -> &'static tokio::sync::watch::Sender<bool> {
    static STALL: std::sync::OnceLock<tokio::sync::watch::Sender<bool>> =
        std::sync::OnceLock::new();
    STALL.get_or_init(|| tokio::sync::watch::channel(true).0)
}
#[cfg(test)]
pub(crate) fn test_stall_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    &LOCK
}
#[cfg(test)]
async fn stall_if_asked(headers: &HeaderMap, live: bool) {
    let Some(phase) = headers.get(TEST_STALL_HEADER) else {
        return;
    };
    if (phase == "live") != live {
        return;
    }
    let mut rx = test_stall().subscribe();
    while !*rx.borrow_and_update() {
        if rx.changed().await.is_err() {
            return;
        }
    }
}
#[cfg(not(test))]
async fn stall_if_asked(_: &HeaderMap, _: bool) {}

pub fn router(state: Arc<ApiState>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(events_ws))
        .with_state(state)
}

/// One frame on `/ws/events`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EventFrame {
    /// The playout revision this frame belongs to (health/settings frames carry the latest).
    pub rev: u64,
    /// Random process identity, shared with `GET /api/v1/health`, never a credential.
    pub epoch: String,
    /// `snapshot` | `channels` | `tally` | `playout` | `show` | `restore` | `autosave` | `health` | `settings` | `heartbeat` | `variableChanged` | `variableDeleted` | `variables`
    pub kind: String,
    #[schema(value_type = Object)]
    pub payload: Value,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SinceQuery {
    /// The last revision the client saw; anything else than the current one gets a snapshot first.
    pub since: Option<u64>,
    /// The access token (browser WebSockets cannot set headers), checked by the gate.
    #[allow(dead_code)]
    pub token: Option<String>,
}

/// WebSocket of engine events (see [`EventFrame`]).
#[utoipa::path(get, path = "/ws/events", tag = "events", params(SinceQuery),
    responses((status = 101, description = "WebSocket upgrade; frames are `EventFrame`s", body = EventFrame),
        (status = 400, description = "`since` is not a revision number", body = ApiProblem),
        (status = 503, description = "engine starting, or too many event sockets", body = ApiProblem)))]
pub(crate) async fn events_ws(
    State(state): State<Arc<ApiState>>,
    q: Result<Query<SinceQuery>, QueryRejection>,
    headers: HeaderMap,
    credential: Option<axum::Extension<super::SocketCredential>>,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiProblem> {
    use axum::response::IntoResponse;
    // The query is judged before the upgrade headers, so `?since=abc` is this problem even on
    // a plain GET; the slot is taken before the upgrade so the refusal is an HTTP 503.
    let Query(q) = q.map_err(|e| {
        tracing::info!(reason = %e.body_text(), "event socket query refused");
        ApiProblem::new(StatusCode::BAD_REQUEST, wording::SINCE_NOT_A_NUMBER)
    })?;
    let ws = match ws {
        Ok(ws) => ws,
        // Not a WebSocket handshake: axum's own answer (426), as before.
        Err(e) => return Ok(e.into_response()),
    };
    let playout = state
        .playout
        .get()
        .cloned()
        .ok_or_else(ApiProblem::starting)?;
    let slot = SocketSlot::take(&state.event_sockets, state.health.remote())
        .ok_or_else(|| ApiProblem::unavailable(wording::TOO_MANY_EVENT_SOCKETS))?;
    let revocation = credential.and_then(|c| c.0.revocation());
    Ok(ws.on_upgrade(move |socket| {
        super::revocable_socket(socket, revocation, move |socket| {
            Box::pin(serve(socket, state, playout, q.since, headers, slot))
        })
    }))
}

fn frame(rev: u64, kind: &str, payload: Value) -> Message {
    let f = EventFrame {
        rev,
        epoch: crate::health::process_epoch().to_owned(),
        kind: kind.into(),
        payload,
    };
    Message::Text(serde_json::to_string(&f).unwrap_or_default().into())
}

/// The frame plus the view it is compared by: `engine.uptime_ms` ticks every second and is
/// not a change worth a frame.
fn health_frame(state: &ApiState, rev: u64) -> (Value, Message) {
    let mut view = super::api_v1::health_view(state);
    let msg = frame(rev, "health", view.clone());
    if let Some(engine) = view.get_mut("engine").and_then(Value::as_object_mut) {
        engine.remove("uptime_ms");
    }
    (view, msg)
}

fn settings_frame(state: &ApiState, rev: u64) -> Message {
    let payload = match state.settings.get() {
        Some(h) => {
            let s = h.snapshot();
            json!({"rev": s.rev, "status": crate::diagnostics::settings_status_for_export(&s.status)})
        }
        None => Value::Null,
    };
    frame(rev, "settings", payload)
}

async fn serve(
    socket: &mut WebSocket,
    state: Arc<ApiState>,
    playout: crate::playout::PlayoutHandle,
    since: Option<u64>,
    headers: HeaderMap,
    _slot: SocketSlot,
) {
    // Subscribe before the snapshot so nothing between the two is missed; events at or below
    // the snapshot's revision are dropped afterwards, whether or not a snapshot frame is sent
    // (a client that is current already has them; R-E finding 8).
    let mut stream = playout.subscribe();
    stall_if_asked(&headers, false).await;
    let Ok(snapshot) = playout.snapshot().await else {
        return;
    };
    let mut rev = snapshot.rev;
    let mut floor = rev;
    if since != Some(rev) {
        let payload = serde_json::to_value(&snapshot).unwrap_or(Value::Null);
        if socket.send(frame(rev, "snapshot", payload)).await.is_err() {
            return;
        }
    }
    let (mut last_health, msg) = health_frame(&state, rev);
    if socket.send(msg).await.is_err() {
        return;
    }
    if socket.send(settings_frame(&state, rev)).await.is_err() {
        return;
    }
    let mut settings_rx = state.settings.get().map(|h| h.subscribe());
    // Editor preview lifecycle (ADR 0145 §12): starting/failed/stopped, the same `PreviewStatus`
    // the lease routes answer; a UI with no Edit view ignores the kind.
    let mut preview_rx = state.preview.as_ref().map(|p| p.subscribe());
    let mut tick = tokio::time::interval(HEALTH_INTERVAL);
    tick.tick().await;
    let mut last_sent = tokio::time::Instant::now();
    loop {
        let msg = tokio::select! {
            // A fresh deadline after every outbound frame: incoming pings cannot postpone it.
            _ = tokio::time::sleep_until(last_sent + std::time::Duration::from_secs(5)) => {
                // Never consult the actor here: its newer events may still be queued.
                frame(rev, "heartbeat", json!({}))
            },
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => continue,
            },
            delivery = async {
                stall_if_asked(&headers, true).await;
                stream.next().await
            } => match delivery {
                None => return,
                Some(Delivery::Event(e)) => {
                    if e.rev <= floor {
                        continue;
                    }
                    rev = e.rev;
                    let kind = serde_json::to_value(e.kind)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    frame(e.rev, &kind, e.payload)
                }
                Some(Delivery::Snapshot(s)) => {
                    rev = s.rev;
                    floor = s.rev;
                    frame(s.rev, "snapshot", serde_json::to_value(&s).unwrap_or(Value::Null))
                }
            },
            settings = async {
                match settings_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => match settings {
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => settings_frame(&state, rev),
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    settings_rx = None;
                    continue;
                }
            },
            preview = async {
                match preview_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => match preview {
                Ok(status) => frame(rev, "editorPreview", serde_json::to_value(&status).unwrap_or(Value::Null)),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    preview_rx = None;
                    continue;
                }
            },
            _ = tick.tick() => {
                let (view, msg) = health_frame(&state, rev);
                if view == last_health {
                    continue;
                }
                last_health = view;
                msg
            }
        };
        if socket.send(msg).await.is_err() {
            return;
        }
        last_sent = tokio::time::Instant::now();
    }
}
