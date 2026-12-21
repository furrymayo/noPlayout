//! Router fragment; mount within `http::RebindableServer` so the scope/token gate covers ALL
//! user routes, not just settings. Internal routes retain their separate launch-token gate.
use super::{ApplyResult, FieldError, Problem, SettingsHandle};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

type PublishedSettings = Arc<OnceLock<SettingsHandle>>;

/// The routes' state: the settings handle once published, and the engine's data directory
/// for the storage paths `GET /settings` reports (GAP-E7; `None` in tests without one).
#[derive(Clone)]
pub struct RouteState {
    slot: PublishedSettings,
    data: Option<PathBuf>,
}

pub fn routes(handle: SettingsHandle) -> Router {
    let slot = Arc::new(OnceLock::new());
    let _ = slot.set(handle);
    pending_routes(slot, None)
}
/// Harness host routes must serve before children start. Settings stay unavailable until
/// recovery finishes, without rebinding or changing the host's original origin.
pub fn pending_routes(slot: PublishedSettings, data: Option<PathBuf>) -> Router {
    Router::new()
        .route("/api/v1/settings", get(snapshot).put(put))
        .route("/api/v1/settings/reapply", post(reapply))
        .route("/api/v1/settings/replace-newer", post(replace_newer))
        .with_state(RouteState { slot, data })
}
fn available(state: &RouteState) -> Result<SettingsHandle, Problem> {
    state.slot.get().cloned().ok_or_else(Problem::stopped)
}
impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            [(header::CONTENT_TYPE, "application/problem+json")],
            Json(self),
        )
            .into_response()
    }
}
/// The peer-filtered settings response; document/status fields remain extensible.
#[derive(serde::Serialize, utoipa::ToSchema)]
struct SettingsResponse {
    /// Settings v1: ui.previewMonitors is true | false | null (automatic, D-056); omission also means automatic.
    #[schema(value_type = Object)]
    document: Value,
    rev: u64,
    status: SettingsPeerStatus,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
struct SettingsPeerStatus {
    /// Structured identity for output lights and tab badges, never parsed from step text.
    #[schema(value_type = Vec<super::Degraded>)]
    degraded: Value,
    /// Full paths from loopback only; null for LAN peers or unavailable storage.
    #[schema(required = true, nullable = true)]
    paths: Option<crate::paths::StoragePaths>,
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
}

/// The settings document, its revision (also the `ETag`) and status. A LAN peer never sees
/// the access token in clear: it reads `accessToken: {set: true|false}` (R1-8, ADR 0115
/// amendment); a loopback peer (the app, for its Copy button) gets the document as saved.
/// `status.paths` names the storage folders (GAP-E7): as they are for a loopback peer (Settings
/// → Storage shows the folder by design, UI.md §4); `null` for a LAN peer.
#[utoipa::path(get, path = "/api/v1/settings", tag = "settings",
    responses((status = 200, description = "`{document, rev, status}` with `ETag: \"<rev>\"`; `status.paths {data, shows, library, logs, backups} | null`, `status.runningNow[]`", body = SettingsResponse), (status = 503, description = "settings not available yet")))]
async fn snapshot(
    State(state): State<RouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Result<Response, Problem> {
    let h = available(&state)?;
    let snapshot = h.snapshot();
    let body = snapshot_for_peer(&snapshot, peer.ip().is_loopback(), state.data.as_deref());
    Ok((
        [(header::ETAG, format!("\"{}\"", snapshot.rev))],
        Json(body),
    )
        .into_response())
}
/// The `GET /settings` body for a peer: the document as saved from loopback, with the access
/// token replaced by `{set}` otherwise (one home: `diagnostics::settings_for_export`). The
/// status (rejected files, backups, degraded steps) is redacted for every peer, as Health and
/// the diagnostics bundle redact it (ADR 0125 §7, R1-11; review R-E finding 4). The storage
/// paths (GAP-E7, ADR 0137 §7) are the exception: a loopback peer reads them as they are;
/// a LAN peer always gets `null`, even when the data directory is outside home.
pub fn snapshot_for_peer(
    snapshot: &super::SettingsSnapshot,
    loopback: bool,
    data: Option<&Path>,
) -> Value {
    let document = if loopback {
        serde_json::to_value(&snapshot.document).unwrap_or(Value::Null)
    } else {
        crate::diagnostics::settings_for_export(&snapshot.document)
    };
    let mut fields = crate::diagnostics::settings_status_for_export(&snapshot.status)
        .as_object()
        .cloned()
        .unwrap_or_default();
    // Extract from the already redacted status; never reserialize the unfiltered text.
    let degraded = fields.remove("degraded").unwrap_or_else(|| json!([]));
    let paths = if loopback {
        data.map(crate::paths::storage_paths)
    } else {
        None
    };
    serde_json::to_value(SettingsResponse {
        document,
        rev: snapshot.rev,
        status: SettingsPeerStatus {
            degraded,
            paths,
            fields,
        },
    })
    .unwrap_or(Value::Null)
}
/// A PUT that sends `accessToken: {set: true}` (the shape a LAN peer read) keeps the stored
/// token; `{set: false}` clears it. Strings and null pass through to validation unchanged.
pub fn keep_stored_token(value: &mut Value, stored: Option<&str>) {
    let Some(field) = value
        .get_mut("server")
        .and_then(Value::as_object_mut)
        .and_then(|s| s.get_mut("accessToken"))
    else {
        return;
    };
    if let Some(set) = field.get("set").and_then(Value::as_bool) {
        *field = match (set, stored) {
            (true, Some(t)) => Value::String(t.to_owned()),
            _ => Value::Null,
        };
    }
}
/// `media.lanImageHosts` is approved only through the launch-token-only routes (ADR 0177
/// §5.3). A PUT from anything but the launch token keeps the stored list, silently, so a LAN
/// Settings page round-trips without harm; the launch token (the app on this computer) may
/// change it. A document that leaves `media.lanImageHosts` out keeps the stored list too: the
/// only way to clear approvals is an explicit empty list from the launch token.
pub fn keep_stored_lan_hosts(value: &mut Value, stored: &[String], launch: bool) {
    let Some(document) = value.as_object_mut() else {
        return;
    };
    let media = document
        .entry("media")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(media) = media.as_object_mut() else {
        return;
    };
    if !launch || !media.contains_key("lanImageHosts") {
        media.insert("lanImageHosts".into(), json!(stored));
    }
}
fn revision(headers: &HeaderMap) -> Result<u64, Problem> {
    headers
        .get(header::IF_MATCH)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.strip_prefix('"')?.strip_suffix('"')?.parse().ok())
        .ok_or_else(|| {
            Problem::new(
                428,
                "Check your settings.",
                json!({"message":"Read the settings before applying changes."}),
            )
        })
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    confirm_restart: Option<String>,
}
/// Apply a whole settings document with `If-Match: "<rev>"` (ADR 0115).
#[utoipa::path(put, path = "/api/v1/settings", tag = "settings",
    params(("If-Match" = String, Header, description = "The revision read, quoted"), ("confirmRestart" = Option<String>, Query, description = "`1` confirms a format/mode restart of an on-air channel (a removal never asks, D-054 b)")),
    request_body(content = Object, description = "The settings document"),
    responses((status = 200, description = "`{rev, warnings}`", body = Object), (status = 409, description = "stale revision"), (status = 422, description = "`{errors}`"), (status = 428, description = "restart confirmation or If-Match needed"), (status = 503, description = "apply failed; `{step, message}` or `{degraded}`")))]
async fn put(
    State(state): State<RouteState>,
    headers: HeaderMap,
    Query(q): Query<Options>,
    credential: Option<axum::Extension<crate::http::SocketCredential>>,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Json<ApplyResult>, Problem> {
    let h = available(&state)?;
    let rev = revision(&headers)?;
    let Json(mut value) = body.map_err(|_| Problem::new(422, "Check your settings.", json!({"errors":[FieldError { path: "/".into(), message: "Check this setting.".into() }]})))?;
    let snapshot = h.snapshot();
    keep_stored_token(&mut value, snapshot.document.server.access_token.as_deref());
    // ADR 0177 §5.3: LAN image approvals change only through the launch-token-only routes or
    // the app itself; an ungated router carries no credential and counts as remote.
    let launch = matches!(
        credential.as_deref(),
        Some(crate::http::SocketCredential::Launch(_))
    );
    keep_stored_lan_hosts(&mut value, &snapshot.document.media.lan_image_hosts, launch);
    h.put(rev, value, q.confirm_restart.as_deref() == Some("1"))
        .await
        .map(Json)
}
/// Retry the saved document from the actual running resource set.
#[utoipa::path(post, path = "/api/v1/settings/reapply", tag = "settings",
    responses((status = 200, description = "`{rev, warnings}`", body = Object), (status = 503, description = "apply failed")))]
async fn reapply(State(state): State<RouteState>) -> Result<Json<ApplyResult>, Problem> {
    let h = available(&state)?;
    h.reapply().await.map(Json)
}
/// Replace a settings file written by a newer noPlayout (backed up first), with `If-Match`.
#[utoipa::path(post, path = "/api/v1/settings/replace-newer", tag = "settings",
    params(("If-Match" = String, Header, description = "The revision read, quoted")),
    responses((status = 200, description = "`{rev, warnings}`", body = Object), (status = 409, description = "stale revision"), (status = 428, description = "If-Match needed")))]
async fn replace_newer(
    State(state): State<RouteState>,
    headers: HeaderMap,
) -> Result<Json<ApplyResult>, Problem> {
    let h = available(&state)?;
    h.replace_newer(revision(&headers)?).await.map(Json)
}

/// The settings routes' OpenAPI paths, merged into `/api/openapi.json` (M4-E).
pub fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(snapshot, put, reapply, replace_newer))]
    struct Doc;
    <Doc as utoipa::OpenApi>::openapi()
}
