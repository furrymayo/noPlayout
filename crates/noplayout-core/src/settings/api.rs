//! Router fragment; mount within `http::RebindableServer` so the scope/token gate covers ALL
//! user routes, not just settings. Internal routes retain their separate launch-token gate.
use super::{ApplyResult, FieldError, Problem, SettingsHandle};
use axum::{
    Json, Router,
    extract::{Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes(handle: SettingsHandle) -> Router {
    Router::new()
        .route("/api/v1/settings", get(snapshot).put(put))
        .route("/api/v1/settings/reapply", post(reapply))
        .route("/api/v1/settings/replace-newer", post(replace_newer))
        .with_state(handle)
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
async fn snapshot(State(h): State<SettingsHandle>) -> Response {
    let snapshot = h.snapshot();
    (
        [(header::ETAG, format!("\"{}\"", snapshot.rev))],
        Json(snapshot),
    )
        .into_response()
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
async fn put(
    State(h): State<SettingsHandle>,
    headers: HeaderMap,
    Query(q): Query<Options>,
    body: Result<Json<Value>, JsonRejection>,
) -> Result<Json<ApplyResult>, Problem> {
    let rev = revision(&headers)?;
    let Json(value) = body.map_err(|_| Problem::new(422, "Check your settings.", json!({"errors":[FieldError { path: "/".into(), message: "Check this setting.".into() }]})))?;
    h.put(rev, value, q.confirm_restart.as_deref() == Some("1"))
        .await
        .map(Json)
}
async fn reapply(State(h): State<SettingsHandle>) -> Result<Json<ApplyResult>, Problem> {
    h.reapply().await.map(Json)
}
async fn replace_newer(
    State(h): State<SettingsHandle>,
    headers: HeaderMap,
) -> Result<Json<ApplyResult>, Problem> {
    h.replace_newer(revision(&headers)?).await.map(Json)
}
