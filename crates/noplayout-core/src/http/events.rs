//! `/ws/events` (PLAN §2.9.2, ADR 0125 §5): JSON frames `{rev, kind, payload}` from the playout
//! service's event stream (`tally`, `playout`, `show`, `restore`, `autosave`), plus `health`
//! (1 Hz, only on change) and `settings` (the store's committed revisions). A client may connect
//! with `?since=<rev>`; unless that is the current revision it first gets one `snapshot` frame,
//! then live events. A lagging subscriber gets a snapshot, never a gap. The same scope/token
//! gate as HTTP applies (the launch token from loopback, ADR 0115).

use super::{ApiProblem, ApiState};
use crate::playout::Delivery;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

/// How often health is sampled for the `health` frame.
pub const HEALTH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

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
    /// `snapshot` | `tally` | `playout` | `show` | `restore` | `autosave` | `health` | `settings`
    pub kind: String,
    #[schema(value_type = Object)]
    pub payload: Value,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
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
        (status = 503, body = ApiProblem)))]
pub async fn events_ws(
    State(state): State<Arc<ApiState>>,
    Query(q): Query<SinceQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiProblem> {
    let playout = state
        .playout
        .get()
        .cloned()
        .ok_or_else(ApiProblem::starting)?;
    Ok(ws.on_upgrade(move |socket| serve(socket, state, playout, q.since)))
}

fn frame(rev: u64, kind: &str, payload: Value) -> Message {
    let f = EventFrame {
        rev,
        kind: kind.into(),
        payload,
    };
    Message::Text(serde_json::to_string(&f).unwrap_or_default().into())
}

/// The frame plus the view it is compared by: `engine.uptime_ms` ticks every second and is
/// not a change worth a frame.
fn health_frame(state: &ApiState, rev: u64) -> (Value, Message) {
    let mut view = serde_json::to_value(state.health.snapshot()).unwrap_or(Value::Null);
    view["listener"] = state
        .listener
        .as_ref()
        .map(|l| serde_json::to_value(l.borrow().clone()).unwrap_or(Value::Null))
        .unwrap_or(Value::Null);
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
    mut socket: WebSocket,
    state: Arc<ApiState>,
    playout: crate::playout::PlayoutHandle,
    since: Option<u64>,
) {
    // Subscribe before the snapshot so nothing between the two is missed; events at or below
    // the snapshot's revision are dropped afterwards.
    let mut stream = playout.subscribe();
    let Ok(snapshot) = playout.snapshot().await else {
        return;
    };
    let mut rev = snapshot.rev;
    let mut floor = 0;
    if since != Some(rev) {
        floor = rev;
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
    let mut tick = tokio::time::interval(HEALTH_INTERVAL);
    tick.tick().await;
    loop {
        let msg = tokio::select! {
            biased;
            incoming = socket.recv() => match incoming {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => continue,
            },
            delivery = stream.next() => match delivery {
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
    }
}
