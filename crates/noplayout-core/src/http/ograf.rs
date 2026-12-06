//! The OGraf Server API (`/ograf/v1`, spec commit 945f8bb; PLAN §2.9.1, ADR 0026, ADR 0126):
//! renderer = channel slot `"1"`–`"4"`, RenderTarget = `{layer}` with 1–998, graphics = the
//! library's graphics by their stable id. Instance ops go to the playout service's direct
//! instance ops (ADR 0123 §10) and show on the strip as "API: <graphic name>". Errors are the
//! same RFC 7807 problems as `/api/v1`; a graphic-method failure answers 550 as the spec says.

use super::api_v1::graphic_in_use;
use super::problem::wording;
use super::{ApiProblem, ApiState};
use crate::channelspec::{DEFAULT_LAYERS, MAX_LAYERS};
use crate::library::GraphicEntry;
use crate::playout::{
    ActionOutcome, Expect, PlayoutHandle, RendererState, wording as playout_wording,
};
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use uuid::Uuid;

/// How long an instance op waits for the graphic's result before answering 500 (the engine
/// itself commits a result by 12 s, ADR 0062).
pub const RESULT_WAIT: std::time::Duration = std::time::Duration::from_secs(14);

type ApiResult<T> = Result<T, ApiProblem>;

pub fn router(state: Arc<ApiState>) -> Router {
    Router::new()
        .route("/ograf/v1", get(server_info))
        .route("/ograf/v1/", get(server_info))
        .route("/ograf/v1/graphics", get(graphics))
        .route(
            "/ograf/v1/graphics/{graphicId}",
            get(graphic).delete(delete_graphic),
        )
        .route("/ograf/v1/graphics/{graphicId}/thumbnail", get(thumbnail))
        .route("/ograf/v1/renderers", get(renderers))
        .route("/ograf/v1/renderers/{rendererId}", get(renderer))
        .route("/ograf/v1/renderers/{rendererId}/target", get(render_target))
        .route(
            "/ograf/v1/renderers/{rendererId}/customActions/{customActionId}",
            post(renderer_custom_action),
        )
        .route(
            "/ograf/v1/renderers/{rendererId}/target/graphicInstance/clear",
            put(clear),
        )
        .route(
            "/ograf/v1/renderers/{rendererId}/target/graphicInstance/load",
            post(load),
        )
        .route(
            "/ograf/v1/renderers/{rendererId}/target/graphicInstance/updateAction",
            post(update_action),
        )
        .route(
            "/ograf/v1/renderers/{rendererId}/target/graphicInstance/playAction",
            post(play_action),
        )
        .route(
            "/ograf/v1/renderers/{rendererId}/target/graphicInstance/stopAction",
            post(stop_action),
        )
        .route(
            "/ograf/v1/renderers/{rendererId}/target/graphicInstance/customActions/{customActionId}",
            post(custom_action),
        )
        .layer(DefaultBodyLimit::max(super::api_v1::BODY_LIMIT))
        .layer(axum::middleware::from_fn(super::api_v1::buffer_body))
        .with_state(state)
}

/// Every `/ograf/v1` path and method, for the conformance test's router walk.
pub const PATHS: &[(&str, &str)] = &[
    ("get", "/"),
    ("get", "/graphics"),
    ("get", "/graphics/{graphicId}"),
    ("delete", "/graphics/{graphicId}"),
    ("get", "/graphics/{graphicId}/thumbnail"),
    ("get", "/renderers"),
    ("get", "/renderers/{rendererId}"),
    ("get", "/renderers/{rendererId}/target"),
    (
        "post",
        "/renderers/{rendererId}/customActions/{customActionId}",
    ),
    (
        "put",
        "/renderers/{rendererId}/target/graphicInstance/clear",
    ),
    (
        "post",
        "/renderers/{rendererId}/target/graphicInstance/load",
    ),
    (
        "post",
        "/renderers/{rendererId}/target/graphicInstance/updateAction",
    ),
    (
        "post",
        "/renderers/{rendererId}/target/graphicInstance/playAction",
    ),
    (
        "post",
        "/renderers/{rendererId}/target/graphicInstance/stopAction",
    ),
    (
        "post",
        "/renderers/{rendererId}/target/graphicInstance/customActions/{customActionId}",
    ),
];

// ---- shared ----

fn playout(state: &ApiState) -> ApiResult<PlayoutHandle> {
    state
        .playout
        .get()
        .cloned()
        .ok_or_else(ApiProblem::starting)
}

fn library(state: &ApiState) -> ApiResult<crate::library::Library> {
    state
        .library
        .clone()
        .ok_or_else(|| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))
}

fn body(b: Result<Bytes, BytesRejection>) -> ApiResult<Value> {
    let bytes = b.map_err(|r| {
        tracing::info!(reason = %r.body_text(), "request body refused");
        ApiProblem::new(StatusCode::PAYLOAD_TOO_LARGE, wording::BODY_TOO_LARGE)
    })?;
    serde_json::from_slice(&bytes).map_err(|e| {
        tracing::info!(reason = %e, "request body refused");
        ApiProblem::invalid(wording::BODY_NOT_JSON)
    })
}

fn required<'a>(body: &'a Value, key: &str) -> ApiResult<&'a Value> {
    body.get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| ApiProblem::invalid(wording::BODY_MISSING_FIELDS))
}

/// `{ "layer": n }` with 1 ≤ n ≤ 998 (ADR 0026, ADR 0108 §3); anything else is "No RenderTarget
/// found" (404) in the spec's terms.
fn layer_of(target: &Value) -> ApiResult<u32> {
    target
        .get("layer")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (1..=MAX_LAYERS).contains(n))
        .ok_or_else(|| ApiProblem::not_found(wording::RENDER_TARGET_INVALID))
}

/// A channel the engine runs (by slot id), with its spec when the manager is present.
pub(crate) struct Channel {
    id: String,
    name: String,
    /// The layer count both surfaces bound targets by (`api_v1::check_target` reads it).
    pub(crate) layers: u32,
    format: Option<noplayout_proto::Format>,
}

async fn channels(state: &ApiState) -> ApiResult<Vec<Channel>> {
    if let Some(manager) = &state.channels {
        let specs = manager.specs().await.map_err(|e| {
            tracing::warn!(error = %e, "channel specs unavailable");
            ApiProblem::unavailable(playout_wording::ENGINE_NOT_ANSWERING)
        })?;
        let mut out: Vec<Channel> = specs
            .into_iter()
            .map(|s| Channel {
                id: s.id,
                name: s.name,
                layers: s.layers,
                format: Some(s.format),
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        return Ok(out);
    }
    // Without a manager (tests, health-only engines) the host bus names the channels.
    let Some(bus) = &state.hostbus else {
        return Ok(vec![]);
    };
    let ids: Vec<String> = bus.layers_watch().borrow().keys().cloned().collect();
    Ok(ids
        .into_iter()
        .map(|id| Channel {
            name: state
                .health
                .channel_name(&id)
                .unwrap_or_else(|| format!("Channel {id}")),
            id,
            layers: DEFAULT_LAYERS,
            format: None,
        })
        .collect())
}

pub(crate) async fn channel(state: &ApiState, id: &str) -> ApiResult<Channel> {
    channels(state)
        .await?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| ApiProblem::not_found(wording::RENDERER_NOT_FOUND))
}

/// A channel's health as the spec's renderer `status` (ADR 0126): any failed process or NDI
/// sender error → ERROR; a sender waiting or slow, or a process still starting → WARNING.
fn renderer_status(health: &crate::health::Health, id: &str) -> Value {
    use crate::health::ChildState;
    use crate::outputs::SenderStateHealth;
    let Some(ch) = health.channels.iter().find(|c| c.id == id) else {
        return json!({"status": "WARNING", "message": "Renderer is starting"});
    };
    let processes = [ch.renderer.as_ref(), ch.output.as_ref()];
    if processes
        .iter()
        .flatten()
        .any(|p| matches!(p.state, ChildState::Failed | ChildState::Missing))
        || ch
            .ndi
            .senders
            .iter()
            .any(|s| s.state == SenderStateHealth::Error)
    {
        return json!({"status": "ERROR", "message": "A renderer or output process has an error"});
    }
    if processes
        .iter()
        .flatten()
        .any(|p| p.state == ChildState::Starting)
        || ch.ndi.senders.iter().any(|s| {
            matches!(
                s.state,
                SenderStateHealth::Waiting | SenderStateHealth::Slow | SenderStateHealth::Off
            )
        })
    {
        return json!({"status": "WARNING", "message": "An output is starting or waiting"});
    }
    json!({"status": "OK", "message": "Renderer is running"})
}

/// What is on each layer of a channel: `(layer, instanceId, graphic {id, name})`.
/// One on-air instance as the Server API sees it (preloads and the test pattern excluded).
struct OccupiedLayer {
    layer: u32,
    instance_id: String,
    /// The engine's generation for `instance_id`: the `Expect` an op on it carries.
    generation: u64,
    /// `GraphicListInfo` for the instance's graphic.
    graphic: Value,
}

async fn occupancies(state: &ApiState, channel: &str) -> Vec<OccupiedLayer> {
    let Some(bus) = &state.hostbus else {
        return vec![];
    };
    let instances: Vec<crate::hostbus::state::LayerView> = bus
        .layers_watch()
        .borrow()
        .get(channel)
        .map(|v| v.instances.clone())
        .unwrap_or_default();
    // The index in memory, read once for the whole request (R-E finding 5).
    let ids = state
        .library
        .as_ref()
        .map(|lib| lib.version_graphic_ids())
        .unwrap_or_default();
    let mut out = vec![];
    for i in instances {
        if i.cued || i.layer == crate::testpattern::LAYER {
            continue;
        }
        let graphic = graphic_list_info(state, &i.graphic_url, &ids).await;
        out.push(OccupiedLayer {
            layer: i.layer,
            instance_id: i.instance_id,
            generation: i.generation,
            graphic,
        });
    }
    out
}

/// `GraphicListInfo` for a manifest URL: the library's stable id (from `ids`, the index read
/// once per request) and the manifest's name when it is one of ours, else the URL as id.
async fn graphic_list_info(
    state: &ApiState,
    manifest_url: &str,
    ids: &BTreeMap<String, Uuid>,
) -> Value {
    let hash = manifest_url
        .strip_prefix("/library/")
        .and_then(|rest| rest.split('/').next())
        .map(str::to_owned);
    if let (Some(lib), Some(hash)) = (state.library.clone(), hash) {
        let id = ids.get(&hash).copied();
        // The one manifest read is disk I/O: off the async handlers.
        let manifest = tokio::task::spawn_blocking(move || lib.version(&hash).ok())
            .await
            .ok()
            .flatten()
            .map(|v| v.manifest);
        if let Some(manifest) = manifest {
            let mut info = json!({
                "id": id.map(|u| u.to_string()).unwrap_or_else(|| manifest_url.to_owned()),
                "name": manifest["name"].as_str().or(manifest["id"].as_str()).unwrap_or(""),
            });
            if let Some(d) = manifest.get("description") {
                info["description"] = d.clone();
            }
            return info;
        }
    }
    let name = manifest_url
        .rsplit('/')
        .next()
        .unwrap_or(manifest_url)
        .trim_end_matches(".ograf.json");
    json!({"id": manifest_url, "name": name})
}

fn list_info(entry: &GraphicEntry) -> Value {
    let mut v = json!({"id": entry.id.to_string(), "name": entry.name});
    if let Some(d) = &entry.description {
        v["description"] = Value::String(d.clone());
    }
    if !entry.thumbnails.is_empty() {
        v["thumbnails"] = Value::Array(entry.thumbnails.clone());
    }
    v
}

fn graphic_id(id: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))
}

async fn entry(state: &ApiState, id: Uuid) -> ApiResult<GraphicEntry> {
    let lib = library(state)?;
    tokio::task::spawn_blocking(move || lib.graphic(id))
        .await
        .map_err(|e| library_error(e.into()))?
        .map_err(library_error)?
        .ok_or_else(|| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))
}

fn library_error(e: anyhow::Error) -> ApiProblem {
    tracing::warn!(error = %format!("{e:#}"), "library operation failed");
    ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::IMPORT_FAILED)
}

// ---- server, graphics ----

async fn server_info() -> Json<Value> {
    Json(json!({
        "name": "noPlayout",
        "description": "noPlayout OGraf playout engine",
        "author": {"name": "noPlayout", "url": "https://github.com/furrymayo/noPlayout"},
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn graphics(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let lib = library(&state)?;
    let list = tokio::task::spawn_blocking(move || lib.graphics())
        .await
        .map_err(|e| library_error(e.into()))?
        .map_err(library_error)?;
    Ok(Json(
        json!({"graphics": list.iter().map(list_info).collect::<Vec<_>>()}),
    ))
}

/// O13: the spec requires `manifest` but lists `metadata`; both are answered (ADR 0026).
async fn graphic(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let id = graphic_id(&id)?;
    let e = entry(&state, id).await?;
    let lib = library(&state)?;
    let hash = e.current.clone();
    let version = tokio::task::spawn_blocking(move || lib.version(&hash))
        .await
        .map_err(|e| library_error(e.into()))?
        .map_err(|_| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))?;
    let created = e
        .versions
        .first()
        .map(|v| iso8601(v.imported_at_utc_ms))
        .unwrap_or_default();
    let updated = e
        .versions
        .last()
        .map(|v| iso8601(v.imported_at_utc_ms))
        .unwrap_or_default();
    Ok(Json(json!({
        "graphic": version.manifest,
        "manifest": version.manifest,
        "metadata": {"createdAt": created, "updatedAt": updated},
    })))
}

/// `2026-12-06T12:34:56Z` from unix milliseconds (no time-zone crate; UTC only).
fn iso8601(ms: u64) -> String {
    let secs = ms / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

#[derive(Debug, Default, Deserialize)]
struct ForceQuery {
    #[serde(default)]
    #[allow(dead_code)]
    force: bool,
}

/// Refused 409 while an instance or rundown item uses the graphic, `force` or not (ADR 0126).
async fn delete_graphic(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(_q): Query<ForceQuery>,
) -> ApiResult<Json<Value>> {
    let id = graphic_id(&id)?;
    let e = entry(&state, id).await?;
    if graphic_in_use(&state, &e).await? {
        return Err(ApiProblem::conflict(wording::GRAPHIC_IN_USE));
    }
    let lib = library(&state)?;
    tokio::task::spawn_blocking(move || lib.delete_graphic(id))
        .await
        .map_err(|e| library_error(e.into()))?
        .map_err(library_error)?;
    Ok(Json(json!({})))
}

#[derive(Debug, Default, Deserialize)]
struct ThumbnailQuery {
    file: Option<String>,
}

async fn thumbnail(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(q): Query<ThumbnailQuery>,
) -> ApiResult<Response> {
    let id = graphic_id(&id)?;
    let Some(file) = q.file.clone().filter(|f| !f.is_empty()) else {
        return Err(ApiProblem::new(
            StatusCode::BAD_REQUEST,
            wording::THUMBNAIL_NOT_FOUND,
        ));
    };
    let e = entry(&state, id).await?;
    let lib = library(&state)?;
    let hash = e.current.clone();
    let wanted = file.clone();
    let bytes = tokio::task::spawn_blocking(move || -> anyhow::Result<Option<Vec<u8>>> {
        let file = wanted;
        let version = lib.version(&hash)?;
        // Only a file the manifest lists, resolved beside the manifest.
        let listed = version.manifest["thumbnails"]
            .as_array()
            .is_some_and(|t| t.iter().any(|t| t["file"].as_str() == Some(file.as_str())));
        if !listed {
            return Ok(None);
        }
        let parent = std::path::Path::new(&version.manifest_path)
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""));
        let rel = parent.join(&file).to_string_lossy().replace('\\', "/");
        Ok(Some(lib.read_asset(&hash, &rel)?))
    })
    .await
    .map_err(|e| library_error(e.into()))?
    .map_err(|_| ApiProblem::not_found(wording::THUMBNAIL_NOT_FOUND))?
    .ok_or_else(|| ApiProblem::not_found(wording::THUMBNAIL_NOT_FOUND))?;
    let mime = match std::path::Path::new(&file)
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "image/png",
    };
    Ok((
        [
            ("content-type", mime),
            ("cache-control", "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response())
}

// ---- renderers ----

async fn renderers(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let list: Vec<Value> = channels(&state)
        .await?
        .into_iter()
        .map(|c| json!({"id": c.id, "name": c.name, "description": format!("Channel {}", c.id)}))
        .collect();
    Ok(Json(json!({"renderers": list})))
}

fn render_target_info(layer: u32, occupancies: &[OccupiedLayer]) -> Value {
    let instances: Vec<Value> = occupancies
        .iter()
        .filter(|o| o.layer == layer)
        .map(|o| json!({"graphicInstanceId": o.instance_id, "graphic": o.graphic}))
        .collect();
    json!({
        "renderTarget": {"layer": layer},
        "name": format!("Layer {layer}"),
        "graphicInstances": instances,
    })
}

async fn renderer_info(state: &ApiState, c: &Channel) -> Value {
    let occ = occupancies(state, &c.id).await;
    let targets: Vec<Value> = (1..=c.layers)
        .map(|l| render_target_info(l, &occ))
        .collect();
    let health = state.health.snapshot();
    let mut info = json!({
        "id": c.id,
        "name": c.name,
        "description": format!("Channel {}", c.id),
        "customActions": [],
        "renderTargetSchema": {
            "type": "object",
            "properties": {"layer": {"type": "integer", "minimum": 1, "maximum": c.layers}},
            "required": ["layer"],
        },
        "status": renderer_status(&health, &c.id),
        "renderTargets": targets,
    });
    if let Some(f) = &c.format {
        let rate = f.rate_num as f64 / f.rate_den.max(1) as f64;
        info["renderCharacteristics"] = json!({
            "resolution": {"width": f.width, "height": f.height},
            "frameRate": (rate * 100.0).round() / 100.0,
            "accessToPublicInternet": true,
        });
    }
    info
}

async fn renderer(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let c = channel(&state, &id).await?;
    Ok(Json(json!({"renderer": renderer_info(&state, &c).await})))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TargetQuery {
    /// A JSON-stringified RenderTargetIdentifier, as the spec says.
    render_target: Option<String>,
}

async fn render_target(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Query(q): Query<TargetQuery>,
) -> ApiResult<Json<Value>> {
    let c = channel(&state, &id).await?;
    let target: Value = q
        .render_target
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .ok_or_else(|| ApiProblem::not_found(wording::RENDER_TARGET_INVALID))?;
    let layer = layer_of(&target)?;
    if layer > c.layers {
        return Err(ApiProblem::not_found(wording::RENDER_TARGET_INVALID));
    }
    let occ = occupancies(&state, &c.id).await;
    Ok(Json(render_target_info(layer, &occ)))
}

/// Renderers have no custom actions in noPlayout (ADR 0126); every id is unknown.
async fn renderer_custom_action(
    State(state): State<Arc<ApiState>>,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    channel(&state, &id).await?;
    Err(ApiProblem::not_found(playout_wording::fill(
        wording::NO_RENDERER_ACTION,
        &[("id", &action.chars().take(64).collect::<String>())],
    )))
}

// ---- graphic instances ----

/// The spec's response for an instance op: wait for the graphic's result; `statusCode` ≥ 400
/// is the spec's 550; no active renderer is 202 `{renderer: "restarting"}` (ADR 0125 §1).
pub(crate) async fn instance_response(o: ActionOutcome) -> Response {
    let instance_id = o.dispatched.instance_id.clone();
    if o.renderer == RendererState::Restarting {
        return (
            StatusCode::ACCEPTED,
            Json(json!({"graphicInstanceId": instance_id, "renderer": "restarting"})),
        )
            .into_response();
    }
    match tokio::time::timeout(RESULT_WAIT, o.result).await {
        Ok(Ok(r)) if r.ok() => {
            let mut v = json!({"graphicInstanceId": instance_id, "statusCode": r.status_code});
            if let Some(m) = r.status_message {
                v["statusMessage"] = Value::String(m);
            }
            if let Some(s) = r.current_step {
                v["currentStep"] = Value::from(s);
            }
            if let Some(p) = r.payload {
                v["result"] = p;
            }
            Json(v).into_response()
        }
        Ok(Ok(r)) => ApiProblem::graphic_failed(r.status_code, r.status_message)
            .with_extra("graphicInstanceId", Value::String(instance_id))
            .into_response(),
        _ => ApiProblem::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            wording::NO_RESULT_FROM_GRAPHIC,
        )
        .with_extra("graphicInstanceId", Value::String(instance_id))
        .into_response(),
    }
}

/// The layer whose on-air instance is `instance_id`, within the body's RenderTarget, and the
/// occupancy the op must still find there (`graphicInstanceId` + generation, decision 15): a
/// re-take between this look-up and the dispatch is refused by the engine, not applied to the
/// new instance.
pub(crate) async fn target_instance(
    state: &ApiState,
    c: &Channel,
    body: &Value,
) -> ApiResult<(u32, Expect)> {
    let layer = layer_of(required(body, "renderTarget")?)?;
    if layer > c.layers {
        return Err(ApiProblem::not_found(wording::RENDER_TARGET_INVALID));
    }
    let instance_id = required(body, "graphicInstanceId")?
        .as_str()
        .ok_or_else(|| ApiProblem::invalid(wording::BODY_MISSING_FIELDS))?;
    let occ = occupancies(state, &c.id).await;
    let held = occ
        .iter()
        .find(|o| o.layer == layer && o.instance_id == instance_id)
        .ok_or_else(|| ApiProblem::not_found(wording::NO_SUCH_INSTANCE))?;
    Ok((layer, Some((held.instance_id.clone(), held.generation))))
}

fn skip_animation(params: &Value) -> bool {
    params
        .get("skipAnimation")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

async fn load(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let body = body(b)?;
    let c = channel(&state, &id).await?;
    let layer = layer_of(required(&body, "renderTarget")?)?;
    // Above the channel's count is "No RenderTarget found" here (ADR 0126 §4), as for the
    // instance ops; `/api/v1` answers the same bound as a 422.
    if layer > c.layers {
        return Err(ApiProblem::not_found(wording::RENDER_TARGET_INVALID));
    }
    let graphic = required(&body, "graphicId")?
        .as_str()
        .ok_or_else(|| ApiProblem::invalid(wording::BODY_MISSING_FIELDS))?;
    let params = required(&body, "params")?;
    let data = params.get("data").cloned();
    let o = playout(&state)?
        .instance_load(&c.id, layer, graphic, data)
        .await?;
    Ok(instance_response(o).await)
}

async fn update_action(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let body = body(b)?;
    let c = channel(&state, &id).await?;
    let (layer, expect) = target_instance(&state, &c, &body).await?;
    let params = required(&body, "params")?;
    let data = required(params, "data")?.clone();
    let o = playout(&state)?
        .instance_update(&c.id, layer, data, expect)
        .await?;
    Ok(instance_response(o).await)
}

async fn play_action(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let body = body(b)?;
    let c = channel(&state, &id).await?;
    let (layer, expect) = target_instance(&state, &c, &body).await?;
    let params = body.get("params").cloned().unwrap_or(json!({}));
    let delta = params.get("delta").and_then(Value::as_i64);
    let goto = params.get("goto").and_then(Value::as_u64);
    let o = playout(&state)?
        .instance_play(&c.id, layer, delta, goto, skip_animation(&params), expect)
        .await?;
    Ok(instance_response(o).await)
}

async fn stop_action(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let body = body(b)?;
    let c = channel(&state, &id).await?;
    let (layer, expect) = target_instance(&state, &c, &body).await?;
    let params = body.get("params").cloned().unwrap_or(json!({}));
    let o = playout(&state)?
        .instance_stop(&c.id, layer, skip_animation(&params), expect)
        .await?;
    Ok(instance_response(o).await)
}

async fn custom_action(
    State(state): State<Arc<ApiState>>,
    Path((id, action)): Path<(String, String)>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let body = body(b)?;
    let c = channel(&state, &id).await?;
    let (layer, expect) = target_instance(&state, &c, &body).await?;
    let params = required(&body, "params")?;
    let payload = params.get("payload").cloned();
    let o = playout(&state)?
        .instance_custom_action(&c.id, layer, &action, payload, expect)
        .await?;
    Ok(instance_response(o).await)
}

/// Clear by filters (any match clears; no filters = everything on the renderer except the
/// reserved layer and preloads).
async fn clear(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let body = body(b)?;
    let c = channel(&state, &id).await?;
    let filters = required(&body, "filters")?
        .as_array()
        .cloned()
        .ok_or_else(|| ApiProblem::invalid(wording::BODY_MISSING_FIELDS))?;
    let occ = occupancies(&state, &c.id).await;
    let handle = playout(&state)?;
    // Which layers match: every filter property that is set must match.
    let mut layers: BTreeMap<u32, (String, u64)> = BTreeMap::new();
    if filters.is_empty() {
        for o in &occ {
            layers.insert(o.layer, (o.instance_id.clone(), o.generation));
        }
    }
    for f in &filters {
        let want_layer = match f.get("renderTarget") {
            Some(t) => Some(layer_of(t)?),
            None => None,
        };
        let want_graphic = f.get("graphicId").and_then(Value::as_str);
        let want_instance = f.get("graphicInstanceId").and_then(Value::as_str);
        for o in &occ {
            let ok = want_layer.is_none_or(|w| w == o.layer)
                && want_instance.is_none_or(|w| w == o.instance_id)
                && want_graphic.is_none_or(|w| o.graphic["id"].as_str() == Some(w));
            if ok {
                layers.insert(o.layer, (o.instance_id.clone(), o.generation));
            }
        }
    }
    let mut cleared = vec![];
    for (layer, (instance_id, generation)) in layers {
        // The instance the look-up matched must still hold the layer (decision 15).
        let expect = Some((instance_id.clone(), generation));
        match handle.instance_clear(&c.id, Some(layer), expect).await {
            Ok(_) => cleared
                .push(json!({"renderTarget": {"layer": layer}, "graphicInstanceId": instance_id})),
            // Gone or re-taken between the look-up and the clear: not ours to report.
            Err(e)
                if matches!(
                    e.kind,
                    crate::playout::ErrorKind::NotOnAir | crate::playout::ErrorKind::NotFound
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Json(json!({"graphicInstances": cleared})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_from_unix_ms() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_765_000_000_000), "2025-12-06T05:46:40Z");
        assert_eq!(iso8601(951_782_400_000), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn render_target_layers_are_1_to_998() {
        assert_eq!(layer_of(&json!({"layer": 1})).unwrap(), 1);
        assert_eq!(layer_of(&json!({"layer": 998})).unwrap(), 998);
        for bad in [
            json!({"layer": 0}),
            json!({"layer": 999}),
            json!({"layer": "3"}),
            json!({"bank": 1}),
            json!(3),
        ] {
            assert_eq!(layer_of(&bad).unwrap_err().status, 404, "{bad}");
        }
    }
}
