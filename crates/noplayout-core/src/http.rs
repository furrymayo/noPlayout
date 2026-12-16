//! The engine's HTTP server: health, immutable validated library assets (M1), the
//! loopback-only internal routes (E-034: they need the per-launch token), and the M2 output
//! routes: the monitor WebSocket, NDI "Check again", the test pattern and its embedded package.

#[cfg(test)]
mod api_tests;
pub mod api_v1;
pub mod editor;
pub mod editor_assets;
pub mod editor_library;
pub mod editor_transfer;
pub mod events;
pub mod ograf;
pub mod openapi;
pub mod problem;
mod rebind;
mod upload_body;
pub use problem::ApiProblem;
#[cfg(test)]
pub(crate) use rebind::refuse;
pub use rebind::{
    ENV_DEV_ORIGIN, ListenerApplied, ListenerStatus, RebindableServer, RouterPublisher, dev_origin,
    gated, suggest_port,
};

use crate::TOKEN_HEADER;
use crate::health::{Health, HealthState};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::Notify;

/// State shared by the handlers.
pub struct ApiState {
    pub health: HealthState,
    /// Validated package snapshots; `None` is used by health-only test servers.
    pub library: Option<crate::library::Library>,
    /// The launch token the internal routes, the monitor sockets and the gate check (ADR 0136
    /// §2, persistent and rotatable); a fixed `None` disables the internal routes.
    pub token: Arc<crate::token::LaunchToken>,
    /// Notified when an authorised shutdown request arrives.
    pub shutdown: Arc<Notify>,
    /// The host protocol (`/ws/host/<channel>`) and dev control; `None` in health-only servers.
    pub hostbus: Option<crate::hostbus::HostBus>,
    /// Built `web/host` (`renderer.html`, `ograf-host.js`) served at `/host/`.
    pub host_dir: Option<std::path::PathBuf>,
    /// Where dev-control faults go (the engine's supervisor).
    pub faults: Option<tokio::sync::mpsc::UnboundedSender<crate::ctl::Fault>>,
    /// The monitor relay (`/ws/monitor/<channel>/<source>`, M2-D6); `None`: route absent.
    pub monitor: Option<crate::monitor::Hub>,
    /// Requests for the output process (`NdiCheckAgain`), carried out by the supervisor.
    pub outputs: Option<tokio::sync::mpsc::UnboundedSender<crate::outputs::Request>>,
    /// The playout service (M4-E, ADR 0125): set once it has started; routes answer 503
    /// "still starting" before that.
    pub playout: Arc<std::sync::OnceLock<crate::playout::PlayoutHandle>>,
    /// The channel manager: names, layer counts and formats for `/ograf/v1` renderers.
    pub channels: Option<crate::channels::ChannelManager>,
    /// The settings store, once published (shared with the settings routes).
    pub settings: Arc<std::sync::OnceLock<crate::settings::SettingsHandle>>,
    /// The public listener's state for Health (`listener`, ADR 0125 §8).
    pub listener: Option<tokio::sync::watch::Receiver<ListenerStatus>>,
    /// The engine's data directory (`logs/` for the diagnostics bundle).
    pub data: Option<std::path::PathBuf>,
    /// Open `/ws/events` sockets, capped at `events::MAX_EVENT_SOCKETS` (ADR 0125 §4).
    pub event_sockets: Arc<std::sync::atomic::AtomicUsize>,
    /// The single shared editor document actor (ADR 0155, mounted per ADR 0157); `None` disables
    /// every `/api/v1/editor/*` route (health-only servers, or an editor store that failed to open).
    pub editor: Option<crate::editor::EditorHandle>,
    /// Save = publish (ADR 0146 §3–4, ADR 0159); `None` withholds the Save route.
    pub saver: Option<Arc<crate::editor::save::Saver>>,
    /// The editor preview supervisor (ADR 0145); `None` withholds the preview lease routes.
    pub preview: Option<crate::editor::preview::PreviewHandle>,
    /// The editor reference-image store (ADR 0162 §D4, D4.3); `None` withholds its routes.
    pub references: Option<crate::editor::references::ReferenceStore>,
}

impl Default for ApiState {
    /// A health-only state: every optional service absent, no launch token.
    fn default() -> Self {
        Self {
            health: HealthState::new(),
            library: None,
            token: crate::token::LaunchToken::fixed(None),
            shutdown: Arc::new(Notify::new()),
            hostbus: None,
            host_dir: None,
            faults: None,
            monitor: None,
            outputs: None,
            playout: Arc::new(std::sync::OnceLock::new()),
            channels: None,
            settings: Arc::new(std::sync::OnceLock::new()),
            listener: None,
            data: None,
            event_sockets: Arc::default(),
            editor: None,
            saver: None,
            preview: None,
            references: None,
        }
    }
}

impl std::fmt::Debug for ApiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiState")
            .field("library", &self.library)
            .field("token", &self.token)
            .field("hostbus", &self.hostbus.is_some())
            .field("host_dir", &self.host_dir)
            .field("monitor", &self.monitor.is_some())
            .field("playout", &self.playout.get().is_some())
            .field("channels", &self.channels.is_some())
            .field("settings", &self.settings.get().is_some())
            .field("data", &self.data)
            .field("editor", &self.editor.is_some())
            .field("saver", &self.saver.is_some())
            .field("preview", &self.preview.is_some())
            .field("references", &self.references.is_some())
            .finish_non_exhaustive()
    }
}

pub fn router(state: Arc<ApiState>) -> Router {
    base_router(state.clone()).route("/api/v1/health", get(health).with_state(state))
}

/// Full control surface (M4-E, ADR 0125): the base routes plus `/api/v1`, `/ograf/v1`,
/// `/ws/events`, the OpenAPI document and the settings routes. The settings handle slot in
/// `state.settings` is published once after settings startup, so harness host traffic can
/// start before recovery without exposing a partial document (ADR 0121 §9); the playout slot
/// likewise answers 503 "still starting" until the service is up.
pub fn router_with_settings(state: Arc<ApiState>) -> Router {
    base_router(state.clone()).merge(user_router(state))
}

/// The user routes alone (everything the scope/token gate covers), with their OpenAPI document.
pub fn user_router(state: Arc<ApiState>) -> Router {
    let (routed, doc) = api_v1::router(state.clone())
        .merge(events::router(state.clone()))
        .split_for_parts();
    let doc = openapi::document(doc);
    routed
        .merge(ograf::router(state.clone()))
        .merge(openapi::router(doc))
        .merge(
            // Settings routes read their body as `Json` or not at all; the same drain applies.
            crate::settings::pending_routes(state.settings.clone(), state.data.clone())
                .layer(axum::middleware::from_fn(api_v1::buffer_body)),
        )
}

/// The private loopback origin's router (ADR 0121 §7, ADR 0125 §8): renderer assets, host
/// protocol and internal routes ungated as before, and the user routes behind the document's
/// access token (`policy` follows the settings document; every peer here is loopback, so the
/// launch token admits the app). This is how the app reaches Settings → Remote control when
/// the public port could not be bound. `private_port` is this origin's port: a state-changing
/// request whose `Origin` is this origin comes from a page the renderer loaded and needs the
/// launch token (graphics running in CEF have none; R-E finding 6).
pub fn private_router(
    state: Arc<ApiState>,
    policy: Arc<std::sync::RwLock<crate::settings::Server>>,
    private_port: u16,
) -> Router {
    let remote = state.health.remote();
    let token = state.token.clone();
    base_router(state.clone())
        .route(
            "/editor/drafts/{leaseId}/{draftHash}/{*asset}",
            get(editor::draft_asset).with_state(state.clone()),
        )
        .merge(gated(
            user_router(state),
            policy,
            token,
            private_port,
            Some(remote),
        ))
}

fn base_router(state: Arc<ApiState>) -> Router {
    Router::new()
        .route("/library/{hash}/{*asset}", get(library_asset))
        .route("/host/{*asset}", get(host_asset))
        .route("/out/{channel}/preview", get(preview_page))
        .route("/builtin/test-pattern/{*asset}", get(test_pattern_asset))
        .route("/ws/host/{channel}", get(host_ws))
        .route("/ws/editor/{session}", get(editor_ws))
        .route("/ws/monitor/{channel}/{source}", get(monitor_ws))
        .route("/api/v1/outputs/ndi/check", post(ndi_check))
        .route("/api/v1/outputs/test-pattern", post(test_pattern))
        .route("/api/v1/internal/shutdown", post(shutdown))
        .route("/api/v1/internal/ctl", post(ctl))
        .with_state(state)
}

/// `?token=` on the monitor WebSocket: browser WebSockets cannot set headers (ADR 0093).
#[derive(Debug, Default, serde::Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

/// `/out/<channel>/preview` (PLAN §2.10.2 role page; ADR 0124 §2): the host runtime in role
/// `preview`, which the standby renderer's preview browser loads. Served as a redirect to the
/// built `renderer.html` so its relative assets resolve under `/host/`; a page that lands here
/// registers token-less as a mirror (§2.14), never with authority. The other `/out/` roles are
/// M3's (D-031). An unknown channel is 404.
// TODO(M4-E): this route sits on the base router with no scope check, which is right on the
// private renderer origin; package E's public bind (ADR 0121) decides whether `/out/` is public
// and under the §2.12 access scope (STATUS.md).
async fn preview_page(
    State(state): State<Arc<ApiState>>,
    axum::extract::Path(channel): axum::extract::Path<String>,
) -> Result<axum::response::Redirect, StatusCode> {
    let known = state
        .hostbus
        .as_ref()
        .is_some_and(|bus| bus.channel(&channel).is_some());
    if !known || !channel.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(axum::response::Redirect::temporary(&format!(
        "/host/renderer.html?channel={channel}&role=preview"
    )))
}

/// Credential accepted by the scope/token gate. No credential value crosses the upgrade.
#[derive(Clone)]
pub(crate) enum SocketCredential {
    Launch(tokio::sync::watch::Receiver<()>),
    User,
    Scope,
}

impl SocketCredential {
    fn revocation(self) -> Option<tokio::sync::watch::Receiver<()>> {
        match self {
            Self::Launch(rx) => Some(rx),
            Self::User | Self::Scope => None,
        }
    }
}

pub(crate) async fn socket_revoked(rx: &mut Option<tokio::sync::watch::Receiver<()>>) {
    match rx {
        Some(rx) => {
            let _ = rx.changed().await;
        }
        None => std::future::pending().await,
    }
}

pub(crate) async fn close_rotated_socket(socket: &mut axum::extract::ws::WebSocket) {
    use axum::extract::ws::{CloseFrame, Message};
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        socket.send(Message::Close(Some(CloseFrame {
            code: 1008,
            reason: "launch token changed; reconnect with the new token".into(),
        }))),
    )
    .await;
}

pub(crate) async fn revocable_socket<F>(
    mut socket: axum::extract::ws::WebSocket,
    mut revocation: Option<tokio::sync::watch::Receiver<()>>,
    serve: F,
) where
    F: for<'a> FnOnce(
        &'a mut axum::extract::ws::WebSocket,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>>,
{
    tokio::select! {
        biased;
        _ = socket_revoked(&mut revocation) => close_rotated_socket(&mut socket).await,
        _ = serve(&mut socket) => {},
    }
}

async fn monitor_ws(
    State(state): State<Arc<ApiState>>,
    axum::extract::Path((channel, source)): axum::extract::Path<(String, String)>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(q): Query<TokenQuery>,
    ws: axum::extract::ws::WebSocketUpgrade,
) -> Result<axum::response::Response, (StatusCode, String)> {
    let hub = state
        .monitor
        .clone()
        .ok_or((StatusCode::NOT_FOUND, "no monitor relay\n".to_string()))?;
    let (launch, generation) = state.token.admission();
    // The public gate's user credential never widens this loopback + launch-only route.
    authorize_with(&state, peer, &headers, q.token.as_deref())?;
    // Capture before authorization, then compare against that same admission generation.
    if !launch.as_deref().is_some_and(|t| {
        headers
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .or(q.token.as_deref())
            .is_some_and(|p| crate::hostbus::state::token_eq(p, t))
    }) {
        return Err((
            StatusCode::FORBIDDEN,
            "wrong or missing launch token\n".into(),
        ));
    }
    let revocation = Some(generation);
    let source = crate::monitor::parse_source(&source).ok_or((
        StatusCode::NOT_FOUND,
        "monitor source must be program or preview\n".to_string(),
    ))?;
    if hub.subscribe(&channel, source).is_none() {
        return Err((StatusCode::NOT_FOUND, format!("no channel {channel}\n")));
    }
    Ok(ws
        .max_message_size(noplayout_proto::MAX_FRAME)
        .on_upgrade(move |socket| {
            revocable_socket(socket, revocation, move |socket| {
                Box::pin(hub.serve_ws(channel, source, socket))
            })
        }))
}

/// How long `ndi/check` waits for the supervisor to hand the request to the output process.
const OUTPUT_REQUEST_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The default channel of an output route that names none (one channel until M4).
const DEFAULT_CHANNEL: &str = "1";

#[derive(Debug, Default, serde::Deserialize)]
struct ChannelBody {
    #[serde(default)]
    channel: Option<String>,
}

/// `POST /api/v1/outputs/ndi/check` → `Down::NdiCheckAgain` (M2-D4; UI "Check again").
/// Loopback + launch token only (the M2 contract, ADR 0115 "existing legacy output-control
/// handlers retain their stricter launch-token checks").
#[utoipa::path(post, path = "/api/v1/outputs/ndi/check", tag = "outputs",
    request_body(content = Option<Object>, description = "`{channel?}`"),
    responses((status = 202, description = "`{accepted, channel}`", body = Object), (status = 403, description = "loopback + launch token only"), (status = 503, description = "no supervisor")))]
async fn ndi_check(
    State(state): State<Arc<ApiState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Option<Json<ChannelBody>>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, String)> {
    authorize(&state, peer, &headers)?;
    let channel = body
        .and_then(|Json(b)| b.channel)
        .unwrap_or_else(|| DEFAULT_CHANNEL.to_owned());
    ndi_check_again(&state, channel).await
}

async fn ndi_check_again(
    state: &ApiState,
    channel: String,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, String)> {
    let tx = state.outputs.as_ref().ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        "no supervisor\n".to_string(),
    ))?;
    let (reply, done) = tokio::sync::oneshot::channel();
    tx.send(crate::outputs::Request::NdiCheckAgain {
        channel: channel.clone(),
        reply,
    })
    .map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "no supervisor\n".to_string(),
        )
    })?;
    match tokio::time::timeout(OUTPUT_REQUEST_WAIT, done).await {
        Ok(Ok(Ok(()))) => Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({"accepted": true, "channel": channel})),
        )),
        Ok(Ok(Err(e))) => Err((StatusCode::SERVICE_UNAVAILABLE, format!("{e}\n"))),
        _ => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "the supervisor did not answer\n".to_string(),
        )),
    }
}

#[derive(Debug, serde::Deserialize)]
struct TestPatternBody {
    on: bool,
    #[serde(default)]
    channel: Option<String>,
}

/// `POST /api/v1/outputs/test-pattern {"on": bool}` (M2-D7). Loopback + launch token only.
#[utoipa::path(post, path = "/api/v1/outputs/test-pattern", tag = "outputs",
    request_body(content = Object, description = "`{on: bool, channel?}`"),
    responses((status = 200, description = "`{on, channel}`", body = Object), (status = 403, description = "loopback + launch token only"), (status = 404, description = "no such channel")))]
async fn test_pattern(
    State(state): State<Arc<ApiState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<TestPatternBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    authorize(&state, peer, &headers)?;
    let channel = body.channel.unwrap_or_else(|| DEFAULT_CHANNEL.to_owned());
    set_test_pattern(&state, channel, body.on).await
}

async fn set_test_pattern(
    state: &ApiState,
    channel: String,
    on: bool,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let bus = state
        .hostbus
        .as_ref()
        .ok_or((StatusCode::NOT_FOUND, "no channels\n".to_string()))?;
    let on = crate::testpattern::set(bus, &state.health, &channel, on)
        .await
        .map_err(|e| {
            let code = if e.starts_with("no channel") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            (code, format!("{e}\n"))
        })?;
    Ok(Json(serde_json::json!({"on": on, "channel": channel})))
}

/// The embedded test-pattern package (`fixtures/noplayout-test-pattern`), for the program page.
async fn test_pattern_asset(
    axum::extract::Path(asset): axum::extract::Path<String>,
) -> Result<axum::response::Response, StatusCode> {
    use axum::response::IntoResponse;
    let (mime, bytes) = crate::testpattern::asset(&asset).ok_or(StatusCode::NOT_FOUND)?;
    Ok((
        [
            ("content-type", mime),
            ("cache-control", "no-cache"),
            ("x-content-type-options", "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

async fn host_ws(
    State(state): State<Arc<ApiState>>,
    axum::extract::Path(channel): axum::extract::Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: axum::extract::ws::WebSocketUpgrade,
) -> Result<axum::response::Response, StatusCode> {
    let bus = state.hostbus.clone().ok_or(StatusCode::NOT_FOUND)?;
    bus.channel(&channel).ok_or(StatusCode::NOT_FOUND)?;
    Ok(ws
        .max_message_size(noplayout_proto::MAX_FRAME)
        .on_upgrade(move |socket| bus.serve_socket(channel, peer, socket)))
}

/// `/ws/editor/{session}` (ADR 0145 §11, ADR 0156 §11): the private editor page's socket, one
/// session per preview lease. 404 without a preview supervisor or for a session that is not
/// open; the registration itself (role, loopback, lease inc/token) is checked by the session.
async fn editor_ws(
    State(state): State<Arc<ApiState>>,
    axum::extract::Path(session): axum::extract::Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: axum::extract::ws::WebSocketUpgrade,
) -> Result<axum::response::Response, StatusCode> {
    let bus = state
        .preview
        .as_ref()
        .map(|p| p.sessions().clone())
        .ok_or(StatusCode::NOT_FOUND)?;
    if !bus.exists(&session) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(ws
        .max_message_size(noplayout_proto::MAX_FRAME)
        .on_upgrade(move |socket| bus.serve_socket(session, peer, socket)))
}

async fn host_asset(
    State(state): State<Arc<ApiState>>,
    axum::extract::Path(asset): axum::extract::Path<String>,
) -> Result<axum::response::Response, StatusCode> {
    use axum::response::IntoResponse;
    let dir = state.host_dir.clone().ok_or(StatusCode::NOT_FOUND)?;
    let rel = std::path::Path::new(&asset);
    if !rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(StatusCode::NOT_FOUND);
    }
    let path = dir.join(rel);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    #[cfg(noplayout_m5_identity)]
    let bytes = crate::m5_identity::runtime::host(&asset, bytes).map_err(|reason| {
        tracing::error!(%reason, "M5 identity host response refused");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok((
        [
            ("content-type", asset_mime(&asset)),
            ("cache-control", "no-cache"),
            ("x-content-type-options", "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

/// Loopback + launch token gate for internal routes (E-034); the token is the current one
/// (ADR 0136 §2: rotation switches it at once).
pub(crate) fn authorize(
    state: &ApiState,
    peer: SocketAddr,
    headers: &HeaderMap,
) -> Result<(), (StatusCode, String)> {
    authorize_with(state, peer, headers, None)
}

/// [`authorize`] that also accepts the token from a query string (`?token=`), for browser
/// WebSockets, which cannot set headers (ADR 0093). Loopback only, as every internal route.
fn authorize_with(
    state: &ApiState,
    peer: SocketAddr,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<(), (StatusCode, String)> {
    if !peer.ip().is_loopback() {
        tracing::warn!(%peer, "refused an internal request from a non-loopback address");
        return Err((
            StatusCode::FORBIDDEN,
            "internal routes answer loopback only\n".into(),
        ));
    }
    if state.token.current().is_none() {
        return Err((
            StatusCode::FORBIDDEN,
            "this engine was started without a launch token (set NOPLAYOUT_UI_TOKEN)\n".into(),
        ));
    }
    let presented = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .or(query_token);
    if !presented.is_some_and(|p| state.token.matches(p)) {
        tracing::warn!(%peer, "refused an internal request with a missing or wrong token");
        return Err((
            StatusCode::FORBIDDEN,
            "wrong or missing launch token\n".into(),
        ));
    }
    Ok(())
}

/// How long `ctl` waits for the authoritative page's result. The engine itself resolves every
/// action by then: the page times out a `load` at 10 s, and the bus commits a 504 at 12 s
/// (others 7 s) if no result arrived (ADR 0062). Commands sent before the program page has
/// registered are delivered to it live at registration.
const CTL_RESULT_WAIT: std::time::Duration = std::time::Duration::from_secs(14);

/// Dev control (`noplayout-engine ctl …`): import, command, inspect, faults. Loopback + launch
/// token only.
#[utoipa::path(post, path = "/api/v1/internal/ctl", tag = "internal",
    request_body(content = Object, description = "A `Ctl` request"),
    responses((status = 200, body = Object), (status = 403, description = "loopback + launch token only")))]
async fn ctl(
    State(state): State<Arc<ApiState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<crate::ctl::Ctl>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    use crate::ctl::{Ctl, Fault};
    use serde_json::json;
    authorize(&state, peer, &headers)?;
    let bad = |e: String| (StatusCode::BAD_REQUEST, format!("{e}\n"));
    let channel = |ch: &str| {
        state
            .hostbus
            .as_ref()
            .and_then(|b| b.channel(ch))
            .ok_or_else(|| (StatusCode::NOT_FOUND, format!("no channel {ch}\n")))
    };
    let fault = |f: Fault| {
        state
            .faults
            .as_ref()
            .and_then(|tx| tx.send(f).ok())
            .map(|_| Json(json!({"accepted": true})))
            .ok_or_else(|| {
                (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "no supervisor\n".to_string(),
                )
            })
    };
    match req {
        Ctl::Import { path } => {
            let lib = state
                .library
                .clone()
                .ok_or_else(|| (StatusCode::NOT_FOUND, "no library\n".to_string()))?;
            let v = tokio::task::spawn_blocking(move || {
                let p = std::path::Path::new(&path);
                if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
                    lib.import_zip(p)
                } else {
                    lib.import_folder(p)
                }
            })
            .await
            .map_err(|e| bad(e.to_string()))?
            .map_err(|e| bad(format!("{e:#}")))?;
            Ok(Json(
                json!({"contentHash": v.content_hash, "manifestUrl": v.manifest_url()}),
            ))
        }
        Ctl::Command {
            channel: ch,
            command,
        } => {
            let (d, result) = channel(&ch)?
                .command(command)
                .await
                .map_err(|e| bad(e.to_string()))?;
            let result = tokio::time::timeout(CTL_RESULT_WAIT, result)
                .await
                .ok()
                .and_then(Result::ok);
            Ok(Json(json!({"dispatched": d, "result": result})))
        }
        Ctl::Inspect { channel: ch } => {
            let v = channel(&ch)?
                .inspect()
                .await
                .map_err(|e| bad(e.to_string()))?;
            Ok(Json(serde_json::to_value(v).unwrap_or_default()))
        }
        Ctl::KillRenderer { channel: ch } => {
            channel(&ch)?;
            fault(Fault::KillRenderer { channel: ch })
        }
        Ctl::Hang { channel: ch, ms } => {
            channel(&ch)?;
            fault(Fault::Hang { channel: ch, ms })
        }
        Ctl::HangUi { channel: ch, ms } => {
            channel(&ch)?;
            fault(Fault::HangUi { channel: ch, ms })
        }
        Ctl::KillOutput { channel: ch } => {
            channel(&ch)?;
            fault(Fault::KillOutput { channel: ch })
        }
        Ctl::TestPattern { channel: ch, on } => {
            channel(&ch)?;
            set_test_pattern(&state, ch, on).await
        }
        Ctl::NdiCheck { channel: ch } => {
            channel(&ch)?;
            ndi_check_again(&state, ch).await.map(|(_, j)| j)
        }
    }
}

async fn library_asset(
    State(state): State<Arc<ApiState>>,
    axum::extract::Path((hash, asset)): axum::extract::Path<(String, String)>,
) -> Result<axum::response::Response, StatusCode> {
    use axum::response::IntoResponse;
    let library = state.library.clone().ok_or(StatusCode::NOT_FOUND)?;
    let mime = asset_mime(&asset);
    // Disk I/O must not block the async engine's control handlers.
    let bytes = tokio::task::spawn_blocking(move || {
        let bytes = library
            .read_asset(&hash, &asset)
            .map_err(|_| StatusCode::NOT_FOUND)?;
        #[cfg(noplayout_m5_identity)]
        let bytes = crate::m5_identity::runtime::module(&library, &hash, &asset, bytes).map_err(
            |reason| {
                tracing::error!(%reason, "M5 identity module response refused");
                StatusCode::INTERNAL_SERVER_ERROR
            },
        )?;
        Ok::<_, StatusCode>(bytes)
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;
    let cache = if cfg!(noplayout_m5_identity) {
        "no-store"
    } else {
        "public, max-age=31536000, immutable"
    };
    Ok((
        [
            ("content-type", mime),
            ("cache-control", cache),
            ("x-content-type-options", "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

fn asset_mime(path: &str) -> &'static str {
    match std::path::Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mjs" | "js" => "text/javascript",
        "json" | "map" => "application/json",
        "css" => "text/css",
        "html" | "htm" => "text/html",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn health(State(state): State<Arc<ApiState>>) -> Json<Health> {
    Json(state.health.snapshot())
}

/// Stop the engine. Loopback + launch token only.
#[utoipa::path(post, path = "/api/v1/internal/shutdown", tag = "internal",
    responses((status = 202, description = "shutting down"), (status = 403, description = "loopback + launch token only")))]
async fn shutdown(
    State(state): State<Arc<ApiState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> (StatusCode, String) {
    if let Err(e) = authorize(&state, peer, &headers) {
        return e;
    }
    tracing::info!(%peer, "shutdown requested over the API");
    state.shutdown.notify_one();
    (StatusCode::ACCEPTED, "shutting down\n".into())
}

/// Bind the HTTP listener on loopback. A taken port gets a plain message (IDEA §6).
pub async fn bind(port: u16) -> anyhow::Result<tokio::net::TcpListener> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    tokio::net::TcpListener::bind(addr).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            anyhow::anyhow!(
                "port {port} on 127.0.0.1 is already in use by another program; \
                 start the engine with --port <free port>"
            )
        } else {
            anyhow::anyhow!("could not listen on {addr}: {e}")
        }
    })
}

/// Serve until `shutdown` is notified.
pub async fn serve(
    listener: tokio::net::TcpListener,
    state: Arc<ApiState>,
    stop: Arc<Notify>,
) -> std::io::Result<()> {
    serve_router(listener, router(state), stop).await
}

pub async fn serve_router(
    listener: tokio::net::TcpListener,
    router: Router,
    stop: Arc<Notify>,
) -> std::io::Result<()> {
    let app = router.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(async move { stop.notified().await })
        .await
}

#[cfg(all(test, not(noplayout_m5_identity)))]
mod identity_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::client;
    use std::time::Duration;

    async fn start(ui_token: Option<&str>) -> (u16, Arc<ApiState>, Arc<Notify>) {
        let listener = bind(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(ApiState {
            health: HealthState::new(),
            library: None,
            token: crate::token::LaunchToken::fixed(ui_token.map(str::to_owned)),
            shutdown: Arc::new(Notify::new()),
            hostbus: None,
            host_dir: None,
            faults: None,
            monitor: None,
            outputs: None,
            ..ApiState::default()
        });
        let stop = Arc::new(Notify::new());
        tokio::spawn(serve(listener, state.clone(), stop.clone()));
        (port, state, stop)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_pattern_package_is_served_from_the_binary() {
        let (port, _state, stop) = start(None).await;
        let get = |path: &str| {
            let path = path.to_owned();
            tokio::task::spawn_blocking(move || {
                client::get_text(port, &path, Duration::from_secs(5))
            })
        };
        let manifest = get(&crate::testpattern::manifest_url())
            .await
            .unwrap()
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(v["id"], "noplayout-test-pattern");
        assert_eq!(v["main"], "graphic.mjs");
        let js = get("/builtin/test-pattern/graphic.mjs")
            .await
            .unwrap()
            .unwrap();
        assert!(js.contains("export default TestPattern"));
        let missing = get("/builtin/test-pattern/other.js").await.unwrap();
        assert!(matches!(missing, Err(client::ClientError::Status(404, _))));
        stop.notify_one();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn health_answers_with_engine_running() {
        let (port, _state, stop) = start(None).await;
        let h =
            tokio::task::spawn_blocking(move || client::get_health(port, Duration::from_secs(5)))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(h.engine.state, "running");
        assert_eq!(h.engine.pid, std::process::id());
        stop.notify_one();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shutdown_needs_the_right_token() {
        let (port, state, stop) = start(Some("right")).await;
        let wrong = tokio::task::spawn_blocking(move || {
            client::post_shutdown(port, "wrong", Duration::from_secs(5))
        })
        .await
        .unwrap();
        assert!(
            matches!(&wrong, Err(client::ClientError::Status(403, body)) if body.contains("wrong")),
            "{wrong:?}"
        );
        let notified = state.shutdown.clone();
        let waiter = tokio::spawn(async move { notified.notified().await });
        tokio::task::spawn_blocking(move || {
            client::post_shutdown(port, "right", Duration::from_secs(5))
        })
        .await
        .unwrap()
        .unwrap();
        tokio::time::timeout(Duration::from_secs(5), waiter)
            .await
            .expect("shutdown notified")
            .unwrap();
        stop.notify_one();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shutdown_is_disabled_without_a_token() {
        let (port, _state, stop) = start(None).await;
        let r = tokio::task::spawn_blocking(move || {
            client::post_shutdown(port, "anything", Duration::from_secs(5))
        })
        .await
        .unwrap();
        assert!(
            matches!(r, Err(client::ClientError::Status(403, _))),
            "{r:?}"
        );
        stop.notify_one();
    }

    #[tokio::test]
    async fn taken_port_gets_a_plain_message() {
        let first = bind(0).await.unwrap();
        let port = first.local_addr().unwrap().port();
        let err = bind(port).await.unwrap_err().to_string();
        assert!(err.contains("already in use"), "{err}");
    }
}
