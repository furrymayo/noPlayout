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
use std::sync::{Arc, OnceLock};

type PublishedSettings = Arc<OnceLock<SettingsHandle>>;

pub fn routes(handle: SettingsHandle) -> Router {
    let slot = Arc::new(OnceLock::new());
    let _ = slot.set(handle);
    pending_routes(slot)
}
/// Harness host routes must serve before children start. Settings stay unavailable until
/// recovery finishes, without rebinding or changing the host's original origin.
pub fn pending_routes(slot: PublishedSettings) -> Router {
    Router::new()
        .route("/api/v1/settings", get(snapshot).put(put))
        .route("/api/v1/settings/reapply", post(reapply))
        .route("/api/v1/settings/replace-newer", post(replace_newer))
        .with_state(slot)
}
fn available(slot: &PublishedSettings) -> Result<SettingsHandle, Problem> {
    slot.get().cloned().ok_or_else(Problem::stopped)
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
/// The settings document, its revision (also the `ETag`) and status. A LAN peer never sees
/// the access token in clear: it reads `accessToken: {set: true|false}` (R1-8, ADR 0115
/// amendment); a loopback peer (the app, for its Copy button) gets the document as saved.
#[utoipa::path(get, path = "/api/v1/settings", tag = "settings",
    responses((status = 200, description = "`{document, rev, status}` with `ETag: \"<rev>\"`", body = Object), (status = 503, description = "settings not available yet")))]
async fn snapshot(
    State(slot): State<PublishedSettings>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Result<Response, Problem> {
    let h = available(&slot)?;
    let snapshot = h.snapshot();
    let body = snapshot_for_peer(&snapshot, peer.ip().is_loopback());
    Ok((
        [(header::ETAG, format!("\"{}\"", snapshot.rev))],
        Json(body),
    )
        .into_response())
}
/// The `GET /settings` body for a peer: the document as saved from loopback, with the access
/// token replaced by `{set}` otherwise (one home: `diagnostics::settings_for_export`). The
/// status (rejected files, backups, degraded steps) is redacted for every peer, as Health and
/// the diagnostics bundle redact it (ADR 0125 §7, R1-11; review R-E finding 4).
pub fn snapshot_for_peer(snapshot: &super::SettingsSnapshot, loopback: bool) -> Value {
    let mut v = serde_json::to_value(snapshot).unwrap_or(Value::Null);
    if !loopback {
        v["document"] = crate::diagnostics::settings_for_export(&snapshot.document);
    }
    v["status"] = crate::diagnostics::settings_status_for_export(&snapshot.status);
    v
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
    params(("If-Match" = String, Header, description = "The revision read, quoted"), ("confirmRestart" = Option<String>, Query, description = "`1` confirms an on-air restart/removal")),
    request_body(content = Object, description = "The settings document"),
    responses((status = 200, description = "`{rev, warnings}`", body = Object), (status = 409, description = "stale revision"), (status = 422, description = "`{errors}`"), (status = 428, description = "restart confirmation or If-Match needed"), (status = 503, description = "apply failed; `{step, message}` or `{degraded}`")))]
async fn put(
    State(slot): State<PublishedSettings>,
    headers: HeaderMap,
    Query(q): Query<Options>,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Json<ApplyResult>, Problem> {
    let h = available(&slot)?;
    let rev = revision(&headers)?;
    let Json(mut value) = body.map_err(|_| Problem::new(422, "Check your settings.", json!({"errors":[FieldError { path: "/".into(), message: "Check this setting.".into() }]})))?;
    keep_stored_token(
        &mut value,
        h.snapshot().document.server.access_token.as_deref(),
    );
    h.put(rev, value, q.confirm_restart.as_deref() == Some("1"))
        .await
        .map(Json)
}
/// Retry the saved document from the actual running resource set.
#[utoipa::path(post, path = "/api/v1/settings/reapply", tag = "settings",
    responses((status = 200, description = "`{rev, warnings}`", body = Object), (status = 503, description = "apply failed")))]
async fn reapply(State(slot): State<PublishedSettings>) -> Result<Json<ApplyResult>, Problem> {
    let h = available(&slot)?;
    h.reapply().await.map(Json)
}
/// Replace a settings file written by a newer noPlayout (backed up first), with `If-Match`.
#[utoipa::path(post, path = "/api/v1/settings/replace-newer", tag = "settings",
    params(("If-Match" = String, Header, description = "The revision read, quoted")),
    responses((status = 200, description = "`{rev, warnings}`", body = Object), (status = 409, description = "stale revision"), (status = 428, description = "If-Match needed")))]
async fn replace_newer(
    State(slot): State<PublishedSettings>,
    headers: HeaderMap,
) -> Result<Json<ApplyResult>, Problem> {
    let h = available(&slot)?;
    h.replace_newer(revision(&headers)?).await.map(Json)
}

/// The settings routes' OpenAPI paths, merged into `/api/openapi.json` (M4-E).
pub fn openapi() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(snapshot, put, reapply, replace_newer))]
    struct Doc;
    <Doc as utoipa::OpenApi>::openapi()
}
