//! `/api/v1` (PLAN §2.9.2, ADR 0125): the rundown, Take ID, library, show, restore, health and
//! diagnostics routes over the playout service's `PlayoutHandle`. Every route is registered
//! through `utoipa_axum::routes!`, so the OpenAPI document at `/api/openapi.json` cannot drift
//! from the router. Bodies are capped at 1 MiB except the library import (512 MiB, streamed to
//! a temp file). Errors are [`ApiProblem`]s; nothing above the handle matches strings.

#[path = "variable_routes.rs"]
mod variable_routes;
use super::problem::wording;
use super::{ApiProblem, ApiState};
use crate::library::GraphicEntry;
use crate::playout::{
    ActionOutcome, AdvanceOutcome, ClearOutcome, CueOutcome, PlayoutHandle, RendererState,
    RestoreOutcome, Selector, TakeOutcome, wording as playout_wording,
};
use crate::show::{Edit, Target};
use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::sync::Arc;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;
pub use variable_routes::{
    HiddenActionsBody, ItemLinkBody, VariableAddBody, VariableResetBody, VariableSetBody,
};

/// Request bodies above this are refused (413); the library import has its own cap.
pub const BODY_LIMIT: usize = 1024 * 1024;
/// `POST /api/v1/library/import`: a zip package, streamed to a temp file.
pub const IMPORT_LIMIT: usize = 512 * 1024 * 1024;

type ApiResult<T> = Result<T, ApiProblem>;

/// The `/api/v1` router and its OpenAPI paths.
pub fn router(state: Arc<ApiState>) -> OpenApiRouter {
    let import: OpenApiRouter<Arc<ApiState>> = OpenApiRouter::new()
        .routes(routes!(library_import))
        .layer(DefaultBodyLimit::max(IMPORT_LIMIT));
    let rest: OpenApiRouter<Arc<ApiState>> = OpenApiRouter::new()
        .routes(routes!(health))
        .routes(routes!(diagnostics))
        .routes(routes!(playout_state))
        .routes(routes!(rundown))
        .routes(routes!(rundown_take))
        .routes(routes!(rundown_take_and_advance))
        .routes(routes!(rundown_next_step))
        .routes(routes!(rundown_out))
        .routes(routes!(rundown_clear_layer))
        .routes(routes!(rundown_clear_all))
        .routes(routes!(rundown_edit))
        .routes(routes!(rundown_renumber_preview))
        .routes(routes!(rundown_undo))
        .routes(routes!(rundown_redo))
        .routes(routes!(item_cue))
        .routes(routes!(item_patch_data))
        .routes(routes!(item_update_now))
        .routes(routes!(item_discard_pending))
        .routes(routes!(item_action))
        .routes(routes!(takeid_get))
        .routes(routes!(takeid_cue))
        .routes(routes!(takeid_take))
        .routes(routes!(takeid_next_step))
        .routes(routes!(takeid_out))
        .routes(routes!(takeid_action))
        .routes(routes!(library_list))
        .routes(routes!(library_graphic, library_delete))
        .routes(routes!(shows_list, shows_new))
        .routes(routes!(shows_open))
        .routes(routes!(shows_save))
        .routes(routes!(shows_save_as))
        .routes(routes!(shows_rename))
        .routes(routes!(restore_get, restore_post))
        .routes(routes!(token_rotate))
        .routes(routes!(
            variable_routes::variables_get,
            variable_routes::variables_create
        ))
        .routes(routes!(
            variable_routes::variables_update,
            variable_routes::variables_delete
        ))
        .routes(routes!(variable_routes::variables_set))
        .routes(routes!(variable_routes::variables_add))
        .routes(routes!(variable_routes::variables_start))
        .routes(routes!(variable_routes::variables_stop))
        .routes(routes!(variable_routes::variables_reset))
        .routes(routes!(variable_routes::variables_reset_all))
        .routes(routes!(
            variable_routes::item_link_put,
            variable_routes::item_link_delete
        ))
        .routes(routes!(variable_routes::item_hidden_actions))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn(buffer_body));
    let v1 = rest.merge(import).with_state(state.clone());
    // The editor routes (ADR 0155/0157) ride the same gate and OpenAPI document; they exist only
    // when the engine opened its editor store.
    match &state.editor {
        Some(editor) => v1
            .merge(super::editor::router(editor.clone()))
            .merge(super::editor_library::router(state.clone()))
            .merge(super::editor_assets::router(state.clone()))
            .merge(super::editor_transfer::router(state.clone()))
            .merge(super::editor::impact_router().with_state(state.clone()))
            .merge(super::editor::save_router(state.saver.is_some()).with_state(state.clone()))
            .merge(super::editor::preview_router(state.preview.is_some()).with_state(state.clone()))
            .merge(super::editor::reference_router(state.references.is_some()).with_state(state)),
        None => v1,
    }
}

/// Read the whole request body (capped at [`BODY_LIMIT`]) before the handler runs, so a
/// handler that reads no body never answers while bytes are still arriving: hyper would then
/// close with unread data and the client sees a reset instead of the reply (R-E finding 7). The
/// import route streams its own body and is not behind this layer.
pub(crate) async fn buffer_body(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let (parts, body) = request.into_parts();
    match axum::body::to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => {
            next.run(axum::extract::Request::from_parts(
                parts,
                axum::body::Body::from(bytes),
            ))
            .await
        }
        Err(e) => {
            // Over the cap, or the client went away mid-body (then nobody reads the answer).
            tracing::info!(reason = %e, "request body refused");
            ApiProblem::new(StatusCode::PAYLOAD_TOO_LARGE, wording::BODY_TOO_LARGE).into_response()
        }
    }
}

// ---- shared pieces ----

fn playout(state: &ApiState) -> ApiResult<PlayoutHandle> {
    state
        .playout
        .get()
        .cloned()
        .ok_or_else(ApiProblem::starting)
}

fn parse_body<T: serde::de::DeserializeOwned>(body: &Bytes) -> ApiResult<T> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Err(ApiProblem::invalid(wording::BODY_MISSING_FIELDS));
    }
    serde_json::from_slice(body).map_err(|e| {
        tracing::info!(reason = %e, "request body refused");
        if e.is_data() {
            ApiProblem::invalid(wording::BODY_MISSING_FIELDS)
        } else {
            ApiProblem::invalid(wording::BODY_NOT_JSON)
        }
    })
}

/// An absent or empty body is `None`; anything present must parse.
fn parse_optional<T: serde::de::DeserializeOwned>(body: &Bytes) -> ApiResult<Option<T>> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    parse_body(body).map(Some)
}

fn body(b: Result<Bytes, BytesRejection>) -> ApiResult<Bytes> {
    b.map_err(|r| {
        tracing::info!(reason = %r.body_text(), "request body refused");
        ApiProblem::new(StatusCode::PAYLOAD_TOO_LARGE, wording::BODY_TOO_LARGE)
    })
}

/// `{n}`: a Take ID. A number the show cannot have still goes to the engine so Health lists
/// it (D1 logs unknown Take IDs); text that is no number answers a fixed 404 title (the input
/// is never reflected; R-E finding 13).
fn take_id(n: &str) -> ApiResult<u16> {
    n.parse::<u16>()
        .map_err(|_| ApiProblem::not_found(wording::NO_ITEM_WITH_THAT_NUMBER))
}

fn item_id(id: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| ApiProblem::not_found(wording::ITEM_NOT_FOUND))
}

fn show_id(id: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| ApiProblem::not_found(playout_wording::SHOW_NOT_FOUND))
}

/// The channel's configured layer count bounds every target (ADR 0125 §3; D1 left this to E).
/// The count is the one `/ograf/v1` reports for the renderer (`ograf::channel`: the manager's
/// spec, or the default count for a bus channel without a manager), so both surfaces agree.
pub async fn check_target(state: &ApiState, channel: &str, layer: u32) -> ApiResult<()> {
    if layer == crate::testpattern::LAYER {
        // The engine keeps the reserved-999 rule and its more specific words (ADR 0123 §2).
        return Ok(());
    }
    let layers = match super::ograf::channel(state, channel).await {
        Ok(c) => c.layers,
        // The engine answers "Channel N isn't running." itself; nothing to bound here.
        Err(p) if p.status == StatusCode::NOT_FOUND.as_u16() => return Ok(()),
        Err(p) => return Err(p),
    };
    if layer == 0 || layer > layers {
        return Err(ApiProblem::invalid(playout_wording::fill(
            wording::LAYER_OUT_OF_RANGE,
            &[("n", channel), ("layers", &layers.to_string())],
        ))
        .with_errors(vec![crate::show::ValidationError {
            path: "/target/layer".into(),
            message: playout_wording::fill(
                wording::LAYER_OUT_OF_RANGE,
                &[("n", channel), ("layers", &layers.to_string())],
            ),
        }]));
    }
    Ok(())
}

async fn check_edit_targets(state: &ApiState, edit: &Edit) -> ApiResult<()> {
    let targets: Vec<&Target> = match edit {
        Edit::Add { items, .. } => items.iter().map(|i| &i.target).collect(),
        Edit::Insert { items, .. } | Edit::Paste { items, .. } | Edit::Import { items, .. } => {
            items.iter().map(|i| &i.target).collect()
        }
        Edit::SetTarget { target, .. } => vec![target],
        _ => vec![],
    };
    for t in targets {
        check_target(state, &t.channel_id, t.layer).await?;
    }
    Ok(())
}

// ---- response shapes ----

/// One dispatched action: its identity on the host bus and the renderer state.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActionResponse {
    pub channel: String,
    /// `active`, or `restarting` when no renderer is active: the op changed engine state and
    /// the journal; the page catches up when one registers (the response is then 202).
    #[schema(value_type = String)]
    pub renderer: RendererState,
    /// `{seq, instanceId, generation, slot?}` of the action on the channel's bus.
    #[schema(value_type = Object)]
    pub dispatched: Value,
}

impl From<ActionOutcome> for ActionResponse {
    fn from(o: ActionOutcome) -> Self {
        Self {
            channel: o.channel,
            renderer: o.renderer,
            dispatched: serde_json::to_value(&o.dispatched).unwrap_or(Value::Null),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CueResponse {
    pub item_id: Uuid,
    pub take_id: u16,
    pub channel: String,
    pub layer: u32,
    /// A fresh preload was dispatched (`false`: the same item was already cued unchanged).
    pub preloaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load: Option<ActionResponse>,
}

impl From<CueOutcome> for CueResponse {
    fn from(o: CueOutcome) -> Self {
        Self {
            item_id: o.item_id,
            take_id: o.take_id,
            channel: o.channel,
            layer: o.layer,
            preloaded: o.preloaded,
            load: o.load.map(Into::into),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TakeResponse {
    pub item_id: Uuid,
    pub take_id: u16,
    pub channel: String,
    pub layer: u32,
    /// The preload was used (`false`: loaded then played).
    pub from_preload: bool,
    pub play: ActionResponse,
    /// The selection after the take (D-007: unchanged unless `ui.afterTakeSelectNext`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected: Option<Uuid>,
    /// TAKE & ADVANCE only: the item cued next.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advanced: Option<Uuid>,
    /// TAKE & ADVANCE only: why nothing was cued next ("This is the last item.").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advance_refused: Option<String>,
}

impl From<TakeOutcome> for TakeResponse {
    fn from(o: TakeOutcome) -> Self {
        Self {
            item_id: o.item_id,
            take_id: o.take_id,
            channel: o.channel,
            layer: o.layer,
            from_preload: o.from_preload,
            play: o.play.into(),
            selected: o.selected,
            advanced: None,
            advance_refused: None,
        }
    }
}

impl From<AdvanceOutcome> for TakeResponse {
    fn from(o: AdvanceOutcome) -> Self {
        let mut r = Self::from(o.take);
        match o.advanced {
            Ok(id) => r.advanced = Some(id),
            Err(e) => r.advance_refused = Some(e.message),
        }
        r
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActionsResponse {
    pub actions: Vec<ActionResponse>,
}

/// A channel an all-channels op could not act on, with the plain note (ADR 0125 §2).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelFailure {
    pub channel: String,
    pub note: String,
}

impl From<(String, String)> for ChannelFailure {
    fn from((channel, note): (String, String)) -> Self {
        Self { channel, note }
    }
}

/// CLEAR ALL's answer: every running channel was attempted; `failed` lists the ones that
/// refused (empty when all cleared). Nothing clearable at all is an error instead.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClearAllResponse {
    pub actions: Vec<ActionResponse>,
    pub failed: Vec<ChannelFailure>,
}

/// `POST /restore`'s answer: `restored` is `[channel, instances]` pairs; `failed` lists the
/// channels that could not be seeded (their records are offered again next start).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResponse {
    pub accepted: bool,
    #[schema(value_type = Vec<Object>)]
    pub restored: Vec<(String, usize)>,
    pub skipped: Vec<String>,
    pub failed: Vec<ChannelFailure>,
}

impl From<RestoreOutcome> for RestoreResponse {
    fn from(o: RestoreOutcome) -> Self {
        Self {
            accepted: o.accepted,
            restored: o.restored,
            skipped: o.skipped,
            failed: o.failed.into_iter().map(Into::into).collect(),
        }
    }
}

/// 200 when every renderer is active, 202 `{renderer: "restarting"}` otherwise (ADR 0125 §1).
fn with_renderer_status<T: Serialize>(renderers: &[RendererState], body: T) -> Response {
    let status = if renderers.contains(&RendererState::Restarting) {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    (status, Json(body)).into_response()
}

fn action_response(o: ActionOutcome) -> Response {
    let renderer = o.renderer;
    with_renderer_status(&[renderer], ActionResponse::from(o))
}

fn actions_response(outcomes: Vec<ActionOutcome>) -> Response {
    let renderers: Vec<RendererState> = outcomes.iter().map(|o| o.renderer).collect();
    with_renderer_status(
        &renderers,
        ActionsResponse {
            actions: outcomes.into_iter().map(Into::into).collect(),
        },
    )
}

fn cue_response(o: CueOutcome) -> Response {
    let renderers: Vec<RendererState> = o.load.iter().map(|l| l.renderer).collect();
    with_renderer_status(&renderers, CueResponse::from(o))
}

fn take_response(r: TakeResponse) -> Response {
    let renderer = r.play.renderer;
    with_renderer_status(&[renderer], r)
}

// ---- health, diagnostics, state ----

/// Health, with the settings store's recovery status (never its document) and the public
/// listener's state.
#[utoipa::path(get, path = "/api/v1/health", tag = "health",
    responses((status = 200, description = "The health document; engine.previewMonitorsEffective and engine.previewMonitorsAutomatic are read-only booleans (D-056)", body = Object)))]
pub async fn health(State(state): State<Arc<ApiState>>) -> Json<Value> {
    let mut view = health_view(&state);
    view["settings"] = state
        .settings
        .get()
        .map(|h| crate::diagnostics::settings_status_for_export(&h.snapshot().status))
        .unwrap_or(Value::Null);
    Json(view)
}

/// Shared by GET and health events so Settings never loses the policy on the next frame.
pub(super) fn health_view(state: &ApiState) -> Value {
    let mut view = serde_json::to_value(state.health.snapshot()).unwrap_or(Value::Null);
    let policy = state
        .channels
        .as_ref()
        .map(|c| c.preview_policy())
        .unwrap_or_else(|| crate::preview_policy::Policy::default().current());
    view["engine"]["previewMonitorsEffective"] = json!(policy.effective);
    view["engine"]["previewMonitorsAutomatic"] = json!(policy.automatic);
    view["listener"] = state
        .listener
        .as_ref()
        .map(|l| serde_json::to_value(l.borrow().clone()).unwrap_or(Value::Null))
        .unwrap_or(Value::Null);
    view
}

/// The "Copy diagnostics" bundle: versions, settings with secrets removed, the last 500 log
/// lines (tokens redacted), the health snapshot.
#[utoipa::path(get, path = "/api/v1/diagnostics", tag = "health",
    responses((status = 200, body = crate::diagnostics::Bundle)))]
pub async fn diagnostics(State(state): State<Arc<ApiState>>) -> Json<crate::diagnostics::Bundle> {
    let settings = state.settings.get().map(|h| h.snapshot());
    let launch = state.token.current();
    let mut secrets: Vec<&str> = vec![];
    if let Some(t) = launch.as_deref() {
        secrets.push(t);
    }
    if let Some(t) = settings
        .as_ref()
        .and_then(|s| s.document.server.access_token.as_deref())
    {
        secrets.push(t);
    }
    let health = state.health.snapshot();
    let log_dir = state.data.as_ref().map(|d| crate::paths::log_dir(d));
    let secrets: Vec<String> = secrets.into_iter().map(str::to_owned).collect();
    // The log tail is file I/O: off the async control handlers.
    let mut bundle = tokio::task::spawn_blocking(move || {
        let secrets: Vec<&str> = secrets.iter().map(String::as_str).collect();
        crate::diagnostics::bundle(&health, settings.as_ref(), &secrets, log_dir.as_deref())
    })
    .await
    .unwrap_or_else(|_| crate::diagnostics::bundle(&state.health.snapshot(), None, &[], None));
    // The same `listener` block `GET /api/v1/health` carries (ADR 0125 §8).
    bundle.health["listener"] = state
        .listener
        .as_ref()
        .map(|l| serde_json::to_value(l.borrow().clone()).unwrap_or(Value::Null))
        .unwrap_or(Value::Null);
    Json(bundle)
}

/// The whole playout state at a revision (ADR 0123 §13): show, selection, tally, channels,
/// pending changes, the restore offer, autosave.
#[utoipa::path(get, path = "/api/v1/playout", tag = "playout",
    responses((status = 200, body = crate::playout::PlayoutSnapshot), (status = 503, body = ApiProblem)))]
pub async fn playout_state(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let snapshot = playout(&state)?.snapshot().await?;
    Ok(Json(serde_json::to_value(snapshot).unwrap_or(Value::Null)))
}

// ---- rundown ----

/// The open show document (ADR 0117 shape).
#[utoipa::path(get, path = "/api/v1/rundown", tag = "rundown",
    responses((status = 200, body = Object), (status = 503, body = ApiProblem)))]
pub async fn rundown(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let doc = playout(&state)?.document().await?;
    Ok(Json(serde_json::to_value(doc).unwrap_or(Value::Null)))
}

/// Which item an op acts on; absent = the selected item.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SelectorBody {
    /// `{"by":"selected"}` | `{"by":"channel","channel":"1"}` | `{"by":"item","itemId":"…"}` |
    /// `{"by":"takeId","takeId":10}` | `{"by":"layer","channel":"1","layer":5}` (`out` and
    /// `next-step` only: whatever is on that layer, selection untouched; GAP-E2)
    #[schema(value_type = Option<Object>)]
    pub selector: Option<Selector>,
}

/// TAKE (PLAN §2.7): the selected item, or the body's selector.
#[utoipa::path(post, path = "/api/v1/rundown/take", tag = "rundown",
    request_body(content = Option<SelectorBody>),
    responses((status = 200, body = TakeResponse), (status = 202, description = "renderer restarting", body = TakeResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn rundown_take(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let sel = parse_optional::<SelectorBody>(&body(b)?)?
        .and_then(|s| s.selector)
        .unwrap_or(Selector::Selected);
    let o = playout(&state)?.take(sel).await?;
    Ok(take_response(o.into()))
}

/// TAKE & ADVANCE: take, then cue the next item in rundown order.
#[utoipa::path(post, path = "/api/v1/rundown/take-and-advance", tag = "rundown",
    request_body(content = Option<SelectorBody>),
    responses((status = 200, body = TakeResponse), (status = 202, body = TakeResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn rundown_take_and_advance(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let sel = parse_optional::<SelectorBody>(&body(b)?)?
        .and_then(|s| s.selector)
        .unwrap_or(Selector::Selected);
    let o = playout(&state)?.take_and_advance(sel).await?;
    Ok(take_response(o.into()))
}

/// NEXT STEP on the selected item if on air, else the most recently taken item still on air.
#[utoipa::path(post, path = "/api/v1/rundown/next-step", tag = "rundown",
    request_body(content = Option<SelectorBody>),
    responses((status = 200, body = ActionResponse), (status = 202, body = ActionResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn rundown_next_step(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let sel = parse_optional::<SelectorBody>(&body(b)?)?.and_then(|s| s.selector);
    Ok(action_response(playout(&state)?.next_step(sel).await?))
}

/// OUT: animated exit of the selected / most recently taken on-air item (D-007).
#[utoipa::path(post, path = "/api/v1/rundown/out", tag = "rundown",
    request_body(content = Option<SelectorBody>),
    responses((status = 200, body = ActionResponse), (status = 202, body = ActionResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn rundown_out(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let sel = parse_optional::<SelectorBody>(&body(b)?)?.and_then(|s| s.selector);
    Ok(action_response(playout(&state)?.out(sel).await?))
}

/// A channel + layer; absent = the selected item's layer.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LayerBody {
    pub channel: Option<String>,
    pub layer: Option<u32>,
}

/// CLEAR LAYER (cut, D-007).
#[utoipa::path(post, path = "/api/v1/rundown/clear-layer", tag = "rundown",
    request_body(content = Option<LayerBody>),
    responses((status = 200, body = ActionsResponse), (status = 202, body = ActionsResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn rundown_clear_layer(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let target = match parse_optional::<LayerBody>(&body(b)?)? {
        Some(LayerBody {
            channel: Some(c),
            layer: Some(l),
        }) => {
            // The edge bound applies to an explicit pair too (R-E finding 9).
            check_target(&state, &c, l).await?;
            Some((c, l))
        }
        Some(LayerBody {
            channel: None,
            layer: None,
        })
        | None => None,
        Some(_) => return Err(ApiProblem::invalid(wording::BODY_MISSING_FIELDS)),
    };
    Ok(actions_response(
        playout(&state)?.clear_layer(target).await?,
    ))
}

/// CLEAR ALL: every layer of every running channel except 999; preloads stay. Every channel is
/// attempted; the ones that refused are listed in `failed`.
#[utoipa::path(post, path = "/api/v1/rundown/clear-all", tag = "rundown",
    responses((status = 200, body = ClearAllResponse), (status = 202, body = ClearAllResponse),
        (status = 409, body = ApiProblem), (status = 500, body = ApiProblem)))]
pub async fn rundown_clear_all(State(state): State<Arc<ApiState>>) -> ApiResult<Response> {
    let ClearOutcome { actions, failed } = playout(&state)?.clear_all().await?;
    let renderers: Vec<RendererState> = actions.iter().map(|o| o.renderer).collect();
    Ok(with_renderer_status(
        &renderers,
        ClearAllResponse {
            actions: actions.into_iter().map(Into::into).collect(),
            failed: failed.into_iter().map(Into::into).collect(),
        },
    ))
}

/// One show edit (ADR 0117 `Edit`, tagged by `op`: add, insert, delete, move, duplicate, paste,
/// import, renumber, setTakeId, swapTakeIds, setData, resetData, patchData, setTarget, setLiveUpdate,
/// setPinnedActions, renameItem, groups, Take ID keys). Answers the committed `Change`; a
/// paste, import or duplicate that remapped Take IDs adds `message` (ADR 0117 §9: clients
/// never compose that text). A Take ID conflict is a 409 with `{number, holderItemId,
/// holderName, nextFree?, options[]}` beside the title (GAP-E1).
/// `resetData` takes `{op:'resetData', itemId, data}` and replaces typed data, including linked
/// fallbacks, without writing variables or links. It is one undoable edit, unlike linked
/// typing through `setData`, which still sets the variable.
#[utoipa::path(post, path = "/api/v1/rundown/edits", tag = "rundown",
    request_body(content = Object, description = "An `Edit` object tagged by `op`"),
    responses((status = 200, description = "The committed Change, plus `message` after a remap", body = Object),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn rundown_edit(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let edit: Edit = parse_body(&body(b)?)?;
    check_edit_targets(&state, &edit).await?;
    let pasted = matches!(
        edit,
        Edit::Paste { .. } | Edit::Import { .. } | Edit::Duplicate { .. }
    );
    let change = playout(&state)?.edit(edit).await?;
    let message = pasted.then(|| change.paste_remap_message()).flatten();
    let mut v = serde_json::to_value(change).unwrap_or(Value::Null);
    if let Some(message) = message {
        v["message"] = Value::from(message);
    }
    Ok(Json(v))
}

/// What a renumber would assign, in rundown order (GAP-E4; the Renumber dialog's preview).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenumberPreviewResponse {
    pub assignments: Vec<RenumberAssignment>,
    /// The first and last new number, `null` for an empty selection.
    #[schema(value_type = Option<Object>)]
    pub range: Option<RenumberRange>,
    /// "New Take IDs: 10–15" (ADR 0117 §9: clients never compose this), `null` when empty.
    pub message: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenumberAssignment {
    pub item_id: Uuid,
    pub from: u16,
    pub to: u16,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenumberRange {
    pub from: u16,
    pub to: u16,
}

impl From<crate::show::RenumberPreview> for RenumberPreviewResponse {
    fn from(p: crate::show::RenumberPreview) -> Self {
        let message = p.message();
        Self {
            assignments: p
                .assignments
                .into_iter()
                .map(|(item_id, from, to)| RenumberAssignment { item_id, from, to })
                .collect(),
            range: p.range.map(|(from, to)| RenumberRange { from, to }),
            message,
        }
    }
}

/// Preview a renumber (the `Renumber` body of `{"op":"renumber"}`) without changing anything:
/// every selected item's current and new number. A collision with an untouched item is the
/// same 409 the edit would answer (GAP-E1 shape).
#[utoipa::path(post, path = "/api/v1/rundown/renumber/preview", tag = "rundown",
    request_body(content = Object, description = "`{scope, start, step, grouping}` (ADR 0117 `Renumber`)"),
    responses((status = 200, body = RenumberPreviewResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn rundown_renumber_preview(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<RenumberPreviewResponse>> {
    let spec: crate::show::Renumber = parse_body(&body(b)?)?;
    let preview = playout(&state)?.preview_renumber(spec).await?;
    Ok(Json(preview.into()))
}

/// Undo the last show edit (refused when it would remove or change an on-air item).
#[utoipa::path(post, path = "/api/v1/rundown/undo", tag = "rundown",
    responses((status = 200, body = Object), (status = 409, body = ApiProblem)))]
pub async fn rundown_undo(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let change = playout(&state)?.undo().await?;
    Ok(Json(serde_json::to_value(change).unwrap_or(Value::Null)))
}

/// Redo the last undone show edit.
#[utoipa::path(post, path = "/api/v1/rundown/redo", tag = "rundown",
    responses((status = 200, body = Object), (status = 409, body = ApiProblem)))]
pub async fn rundown_redo(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let change = playout(&state)?.redo().await?;
    Ok(Json(serde_json::to_value(change).unwrap_or(Value::Null)))
}

/// Cue (select + preload) an item by id.
#[utoipa::path(post, path = "/api/v1/rundown/items/{itemId}/cue", tag = "rundown",
    params(("itemId" = String, Path, description = "Rundown item id (UUID)")),
    responses((status = 200, body = CueResponse), (status = 202, body = CueResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn item_cue(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let id = item_id(&id)?;
    Ok(cue_response(playout(&state)?.cue(id).await?))
}

/// Partial data edit (JSON merge patch: a `null` removes the field), applied as ONE edit: every
/// field is validated before any is applied (R-E finding 2). Live-update items send the change
/// to air after 150 ms; others keep it pending.
#[utoipa::path(patch, path = "/api/v1/rundown/items/{itemId}/data", tag = "rundown",
    params(("itemId" = String, Path, description = "Rundown item id (UUID)")),
    request_body(content = Object, description = "Top-level fields to set; null removes"),
    responses((status = 200, description = "The committed Change", body = Object),
        (status = 404, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn item_patch_data(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let id = item_id(&id)?;
    let patch: Map<String, Value> = parse_body(&body(b)?)?;
    if patch.is_empty() {
        return Err(ApiProblem::invalid(wording::BODY_MISSING_FIELDS));
    }
    let fields = patch
        .into_iter()
        .map(|(field, value)| {
            let value = if value.is_null() { None } else { Some(value) };
            (field, value)
        })
        .collect();
    let change = playout(&state)?.edit_data_many(id, fields).await?;
    Ok(Json(serde_json::to_value(change).unwrap_or(Value::Null)))
}

/// Send an item's pending changes (Live updates off) to its on-air instances.
#[utoipa::path(post, path = "/api/v1/rundown/items/{itemId}/update-now", tag = "rundown",
    params(("itemId" = String, Path, description = "Rundown item id (UUID)")),
    responses((status = 200, body = ActionsResponse), (status = 202, body = ActionsResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn item_update_now(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let id = item_id(&id)?;
    Ok(actions_response(playout(&state)?.update_now(id).await?))
}

/// Revert an item's pending fields to the on-air values (an undoable edit).
#[utoipa::path(post, path = "/api/v1/rundown/items/{itemId}/discard-pending", tag = "rundown",
    params(("itemId" = String, Path, description = "Rundown item id (UUID)")),
    responses((status = 200, body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn item_discard_pending(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let id = item_id(&id)?;
    let change = playout(&state)?.discard_pending(id).await?;
    Ok(Json(serde_json::to_value(change).unwrap_or(Value::Null)))
}

/// A custom action on an item's on-air instance (pinned actions, D-032 a). The body is the
/// payload; it is validated against the graphic's schema before anything is sent.
#[utoipa::path(post, path = "/api/v1/rundown/items/{itemId}/action/{actionId}", tag = "rundown",
    params(("itemId" = String, Path, description = "Rundown item id (UUID)"), ("actionId" = String, Path, description = "The manifest's customActions[].id")),
    request_body(content = Option<Object>, description = "The action payload"),
    responses((status = 200, body = ActionResponse), (status = 202, body = ActionResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn item_action(
    State(state): State<Arc<ApiState>>,
    Path((id, action)): Path<(String, String)>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let id = item_id(&id)?;
    let payload: Option<Value> = parse_optional(&body(b)?)?;
    let o = playout(&state)?
        .custom_action(
            crate::playout::ActionTarget::Item { item_id: id },
            &action,
            payload,
        )
        .await?;
    Ok(action_response(o))
}

// ---- Take ID routes (D-005, D-032 b) ----

/// The item with that Take ID (for Settings → Remote control "Try it").
#[utoipa::path(get, path = "/api/v1/takeid/{n}", tag = "takeid",
    params(("n" = u16, Path, description = "Take ID 1–9999")),
    responses((status = 200, description = "The rundown item", body = Object), (status = 404, body = ApiProblem)))]
pub async fn takeid_get(
    State(state): State<Arc<ApiState>>,
    Path(n): Path<String>,
) -> ApiResult<Json<Value>> {
    let n = take_id(&n)?;
    let doc = playout(&state)?.document().await?;
    let item = doc.items.iter().find(|i| i.take_id == n).ok_or_else(|| {
        ApiProblem::not_found(playout_wording::fill(
            playout_wording::NO_ITEM_IN_SHOW,
            &[("n", &n.to_string())],
        ))
    })?;
    Ok(Json(serde_json::to_value(&**item).unwrap_or(Value::Null)))
}

/// RossTalk's `CUE takeid:buffer:layer` override for one cue (optional).
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CueOverride {
    pub channel: Option<String>,
    pub layer: Option<u32>,
}

/// Cue the item with Take ID `n` (select + preload). Unknown → 404 "No item 47 in this show",
/// nothing changes, Health lists it.
#[utoipa::path(post, path = "/api/v1/takeid/{n}/cue", tag = "takeid",
    params(("n" = u16, Path, description = "Take ID 1–9999")),
    request_body(content = Option<CueOverride>),
    responses((status = 200, body = CueResponse), (status = 202, body = CueResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn takeid_cue(
    State(state): State<Arc<ApiState>>,
    Path(n): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let n = take_id(&n)?;
    let target = match parse_optional::<CueOverride>(&body(b)?)? {
        Some(CueOverride {
            channel: Some(channel_id),
            layer: Some(layer),
        }) => {
            check_target(&state, &channel_id, layer).await?;
            Some(Target { channel_id, layer })
        }
        Some(CueOverride {
            channel: None,
            layer: None,
        })
        | None => None,
        Some(_) => return Err(ApiProblem::invalid(wording::BODY_MISSING_FIELDS)),
    };
    Ok(cue_response(playout(&state)?.takeid_cue(n, target).await?))
}

/// Cue and take in one (the Stream Deck / Companion button).
#[utoipa::path(post, path = "/api/v1/takeid/{n}/take", tag = "takeid",
    params(("n" = u16, Path, description = "Take ID 1–9999")),
    responses((status = 200, body = TakeResponse), (status = 202, body = TakeResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn takeid_take(
    State(state): State<Arc<ApiState>>,
    Path(n): Path<String>,
) -> ApiResult<Response> {
    let n = take_id(&n)?;
    Ok(take_response(playout(&state)?.takeid_take(n).await?.into()))
}

/// NEXT STEP on the item's on-air instance (409 "10 Scorebug isn't on air").
#[utoipa::path(post, path = "/api/v1/takeid/{n}/next-step", tag = "takeid",
    params(("n" = u16, Path, description = "Take ID 1–9999")),
    responses((status = 200, body = ActionResponse), (status = 202, body = ActionResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn takeid_next_step(
    State(state): State<Arc<ApiState>>,
    Path(n): Path<String>,
) -> ApiResult<Response> {
    let n = take_id(&n)?;
    Ok(action_response(playout(&state)?.takeid_next_step(n).await?))
}

/// OUT on the item's on-air instance.
#[utoipa::path(post, path = "/api/v1/takeid/{n}/out", tag = "takeid",
    params(("n" = u16, Path, description = "Take ID 1–9999")),
    responses((status = 200, body = ActionResponse), (status = 202, body = ActionResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn takeid_out(
    State(state): State<Arc<ApiState>>,
    Path(n): Path<String>,
) -> ApiResult<Response> {
    let n = take_id(&n)?;
    Ok(action_response(playout(&state)?.takeid_out(n).await?))
}

/// D-032 (b): run a custom action on the on-air instance of the item with Take ID `n`; the
/// body is the payload. 404 "No item 47 in this show", 409 "10 Scorebug isn't on air", 422 with
/// the field errors; nothing is sent on any error.
#[utoipa::path(post, path = "/api/v1/takeid/{n}/action/{actionId}", tag = "takeid",
    params(("n" = u16, Path, description = "Take ID 1–9999"), ("actionId" = String, Path, description = "The manifest's customActions[].id")),
    request_body(content = Option<Object>, description = "The action payload"),
    responses((status = 200, body = ActionResponse), (status = 202, body = ActionResponse),
        (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn takeid_action(
    State(state): State<Arc<ApiState>>,
    Path((n, action)): Path<(String, String)>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Response> {
    let n = take_id(&n)?;
    let payload: Option<Value> = parse_optional(&body(b)?)?;
    Ok(action_response(
        playout(&state)?.takeid_action(n, &action, payload).await?,
    ))
}

// ---- library ----

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LibraryList {
    #[schema(value_type = Vec<Object>)]
    pub graphics: Vec<GraphicEntry>,
}

fn library(state: &ApiState) -> ApiResult<crate::library::Library> {
    state
        .library
        .clone()
        .ok_or_else(|| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))
}

fn library_error(e: anyhow::Error) -> ApiProblem {
    tracing::warn!(error = %format!("{e:#}"), "library operation failed");
    ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::IMPORT_FAILED)
}

/// Every graphic in the library with its stable id and current version.
#[utoipa::path(get, path = "/api/v1/library", tag = "library",
    responses((status = 200, body = LibraryList)))]
pub async fn library_list(State(state): State<Arc<ApiState>>) -> ApiResult<Json<LibraryList>> {
    let lib = library(&state)?;
    let graphics = tokio::task::spawn_blocking(move || lib.graphics())
        .await
        .map_err(|e| library_error(e.into()))?
        .map_err(library_error)?;
    Ok(Json(LibraryList { graphics }))
}

fn graphic_id(id: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(id).map_err(|_| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))
}

/// One graphic with its manifest.
#[utoipa::path(get, path = "/api/v1/library/{graphicId}", tag = "library",
    params(("graphicId" = String, Path, description = "The library's stable graphic id")),
    responses((status = 200, body = Object), (status = 404, body = ApiProblem)))]
pub async fn library_graphic(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let id = graphic_id(&id)?;
    let lib = library(&state)?;
    let (entry, version) = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let entry = lib.graphic(id)?;
        let version = match &entry {
            Some(e) => Some(lib.version(&e.current)?),
            None => None,
        };
        Ok((entry, version))
    })
    .await
    .map_err(|e| library_error(e.into()))?
    .map_err(library_error)?;
    let (Some(entry), Some(version)) = (entry, version) else {
        return Err(ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY));
    };
    let mut v = serde_json::to_value(&entry).unwrap_or(Value::Null);
    v["manifest"] = version.manifest;
    Ok(Json(v))
}

/// Is the graphic (any of its versions) on air, cued or in the rundown?
pub async fn graphic_in_use(state: &ApiState, entry: &GraphicEntry) -> ApiResult<bool> {
    let handle = playout(state)?;
    if handle.graphic_in_use(&entry.id.to_string()).await? {
        return Ok(true);
    }
    for v in &entry.versions {
        if handle.graphic_in_use(&v.hash).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Remove a graphic and its versions; 409 while an instance or rundown item uses it.
#[utoipa::path(delete, path = "/api/v1/library/{graphicId}", tag = "library",
    params(("graphicId" = String, Path, description = "The library's stable graphic id")),
    responses((status = 200, body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn library_delete(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let id = graphic_id(&id)?;
    let lib = library(&state)?;
    let entry = {
        let lib = lib.clone();
        tokio::task::spawn_blocking(move || lib.graphic(id))
            .await
            .map_err(|e| library_error(e.into()))?
            .map_err(library_error)?
            .ok_or_else(|| ApiProblem::not_found(wording::GRAPHIC_NOT_IN_LIBRARY))?
    };
    if graphic_in_use(&state, &entry).await? {
        return Err(ApiProblem::conflict(wording::GRAPHIC_IN_USE));
    }
    tokio::task::spawn_blocking(move || lib.delete_graphic(id))
        .await
        .map_err(|e| library_error(e.into()))?
        .map_err(library_error)?;
    Ok(Json(json!({"deleted": id})))
}

/// Import an OGraf package zip (multipart field `file`, up to 512 MiB, streamed to a file
/// staged under the library root and removed on every exit path, validated by the library
/// before it is published).
#[utoipa::path(post, path = "/api/v1/library/import", tag = "library",
    request_body(content = Vec<u8>, content_type = "multipart/form-data", description = "field `file`: the zip"),
    responses((status = 200, description = "The imported graphic", body = Object), (status = 413, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn library_import(
    State(state): State<Arc<ApiState>>,
    multipart: Multipart,
) -> ApiResult<Json<Value>> {
    let mut progress = ImportProgress::start();
    let result = library_import_inner(&state, multipart, &mut progress).await;
    let ms = progress.started.elapsed().as_millis() as u64;
    let home = crate::diagnostics::home_dir();
    let answer = match result {
        Ok(response) => {
            let name = crate::diagnostics::redact_text(
                response.0["name"].as_str().unwrap_or_default(),
                &[],
                home.as_deref(),
            );
            tracing::info!(name = %name, id = %response.0["id"], bytes = progress.bytes, ms, "import finished");
            Ok(response)
        }
        Err(failure) => {
            log_import_failure(
                &failure.reason,
                progress.stage,
                progress.bytes,
                ms,
                home.as_deref(),
            );
            Err(failure.problem)
        }
    };
    progress.finished = true;
    answer
}

/// The handler owns both progress and its cancellation guard. Dropping an in-flight
/// inner future releases its borrow first, so Drop sees the latest stage/byte count.
struct ImportProgress {
    stage: &'static str,
    bytes: u64,
    started: std::time::Instant,
    finished: bool,
    dispatch: tracing::Dispatch,
}

impl ImportProgress {
    fn start() -> Self {
        let progress = Self {
            stage: "upload",
            bytes: 0,
            started: std::time::Instant::now(),
            finished: false,
            dispatch: tracing::dispatcher::get_default(Clone::clone),
        };
        tracing::info!("import started");
        progress
    }
}

impl Drop for ImportProgress {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let reason = if self.stage == "import" {
            "request cancelled before an answer (client gone); the package import may still complete"
        } else {
            "request cancelled before an answer (client gone)"
        };
        // Cancellation can drop the future outside its last poll's subscriber scope.
        tracing::dispatcher::with_default(&self.dispatch, || {
            log_import_failure(
                reason,
                self.stage,
                self.bytes,
                self.started.elapsed().as_millis() as u64,
                None,
            );
        });
    }
}

/// Keep diagnostic causes separate from the existing public problem response. All logging
/// belongs to the outer handler, including I/O and task errors that return through `?`.
struct ImportFailure {
    problem: ApiProblem,
    reason: String,
}

impl From<ApiProblem> for ImportFailure {
    fn from(problem: ApiProblem) -> Self {
        Self {
            reason: problem.title.clone(),
            problem,
        }
    }
}

fn import_operation_error(error: impl Into<anyhow::Error>) -> ImportFailure {
    ImportFailure {
        problem: ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::IMPORT_FAILED),
        reason: format!("{:#}", error.into()),
    }
}

fn import_multipart_error(error: axum::extract::multipart::MultipartError) -> ImportFailure {
    ImportFailure {
        problem: ApiProblem::new(
            error.status(),
            if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                wording::BODY_TOO_LARGE
            } else {
                wording::IMPORT_FAILED
            },
        ),
        reason: error.body_text(),
    }
}

pub(super) fn log_import_failure(
    reason: &str,
    stage: &str,
    bytes: u64,
    ms: u64,
    home: Option<&std::path::Path>,
) {
    let reason = crate::diagnostics::redact_text(reason, &[], home);
    tracing::warn!(stage, reason = %reason, bytes, ms, "import failed");
}

async fn library_import_inner(
    state: &ApiState,
    mut multipart: Multipart,
    progress: &mut ImportProgress,
) -> Result<Json<Value>, ImportFailure> {
    let lib = library(state)?;
    // The guard lives in this handler: an abort, a refused field, a write error or a failed
    // import all drop it, and with it the file (R-E finding 3).
    let mut staged: Option<crate::library::StagedUpload> = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(import_multipart_error)?
    {
        // Only the first `file` field is the package; the rest of the body is read and
        // dropped so the reply never races unread bytes (finding 7).
        if field.name() != Some("file") || staged.is_some() {
            while field
                .chunk()
                .await
                .map_err(import_multipart_error)?
                .is_some()
            {}
            continue;
        }
        let upload = {
            let lib = lib.clone();
            tokio::task::spawn_blocking(move || lib.stage_upload())
                .await
                .map_err(import_operation_error)?
                .map_err(import_operation_error)?
        };
        let mut file = tokio::fs::File::create(upload.path())
            .await
            .map_err(import_operation_error)?;
        staged = Some(upload);
        while let Some(chunk) = field.chunk().await.map_err(import_multipart_error)? {
            // Count received bytes, even when the following disk write fails.
            progress.bytes += chunk.len() as u64;
            tokio::io::AsyncWriteExt::write_all(&mut file, &chunk)
                .await
                .map_err(import_operation_error)?;
        }
        tokio::io::AsyncWriteExt::flush(&mut file)
            .await
            .map_err(import_operation_error)?;
    }
    let Some(staged) = staged else {
        return Err(ApiProblem::invalid(wording::IMPORT_NOT_A_ZIP).into());
    };
    progress.stage = "import";
    let path = staged.path().to_path_buf();
    let result = tokio::task::spawn_blocking(move || {
        lib.import_zip(&path).and_then(|v| {
            let id = lib.graphic_id_of(&v.content_hash)?;
            Ok((v, id))
        })
    })
    .await
    .map_err(import_operation_error)?;
    drop(staged);
    match result {
        Ok((version, id)) => Ok(Json(json!({
            "id": id,
            "contentHash": version.content_hash,
            "manifestUrl": version.manifest_url(),
            "name": version.manifest["name"],
            "manifestId": version.manifest["id"],
        }))),
        Err(error) => Err(ImportFailure {
            problem: ApiProblem::invalid(wording::IMPORT_FAILED).with_detail(error.to_string()),
            reason: format!("{error:#}"),
        }),
    }
}

// ---- shows ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct NameBody {
    pub name: String,
}

/// Every show in the shows folder.
#[utoipa::path(get, path = "/api/v1/shows", tag = "shows",
    responses((status = 200, description = "`{shows: [{id, name}]}`", body = Object)))]
pub async fn shows_list(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let shows = playout(&state)?.list_shows().await?;
    Ok(Json(json!({"shows": shows})))
}

/// Create and open a new empty show (refused while anything is on air).
#[utoipa::path(post, path = "/api/v1/shows", tag = "shows",
    request_body = NameBody,
    responses((status = 200, description = "`{id, name, revision}`", body = Object), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn shows_new(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let NameBody { name } = parse_body(&body(b)?)?;
    let info = playout(&state)?.new_show(&name).await?;
    Ok(Json(serde_json::to_value(info).unwrap_or(Value::Null)))
}

/// Open a show (refused while anything is on air: "Clear the graphics on air before opening
/// another show.").
#[utoipa::path(post, path = "/api/v1/shows/{showId}/open", tag = "shows",
    params(("showId" = String, Path, description = "Show id (UUID)")),
    responses((status = 200, body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem)))]
pub async fn shows_open(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let id = show_id(&id)?;
    let info = playout(&state)?.open_show(id).await?;
    Ok(Json(serde_json::to_value(info).unwrap_or(Value::Null)))
}

/// Write the open show now (autosave already runs 1 s after every edit). Answers 202 with the
/// autosave status; the `autosave` event reports the outcome.
#[utoipa::path(post, path = "/api/v1/shows/save", tag = "shows",
    responses((status = 202, description = "`{state, reason?}`", body = Object)))]
pub async fn shows_save(State(state): State<Arc<ApiState>>) -> ApiResult<Response> {
    let status = playout(&state)?.save_now().await?;
    Ok((StatusCode::ACCEPTED, Json(status)).into_response())
}

/// Save the open show under a new name as a new show (and open that copy).
#[utoipa::path(post, path = "/api/v1/shows/save-as", tag = "shows",
    request_body = NameBody,
    responses((status = 200, body = Object), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn shows_save_as(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let NameBody { name } = parse_body(&body(b)?)?;
    let info = playout(&state)?.save_as(&name).await?;
    Ok(Json(serde_json::to_value(info).unwrap_or(Value::Null)))
}

/// Rename the open show (an undoable edit).
#[utoipa::path(post, path = "/api/v1/shows/rename", tag = "shows",
    request_body = NameBody,
    responses((status = 200, description = "The committed Change", body = Object), (status = 422, body = ApiProblem)))]
pub async fn shows_rename(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let NameBody { name } = parse_body(&body(b)?)?;
    let change = playout(&state)?.rename_show(&name).await?;
    Ok(Json(serde_json::to_value(change).unwrap_or(Value::Null)))
}

// ---- launch token (ADR 0136 §2, D-054 a) ----

/// Rotate the launch token: loopback peers presenting the current token only (the Origin/Host
/// gate applies as to every state-changing POST). The new token is written to `engine.token`
/// first, the gate switches to it at once (the old one is refused from this response on), and it
/// is returned here once: `{token}`. Rotations serialize. Every controller needs the new token.
#[utoipa::path(post, path = "/api/v1/token/rotate", tag = "token",
    responses((status = 200, description = "`{token}`, the new launch token", body = Object),
        (status = 401, description = "missing or obsolete launch token", body = ApiProblem),
        (status = 403, description = "not loopback", body = ApiProblem),
        (status = 409, description = "the token comes from the environment and cannot be rotated", body = ApiProblem),
        (status = 500, body = ApiProblem)))]
pub async fn token_rotate(
    State(state): State<Arc<ApiState>>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    if let Err((status, _)) = super::authorize(&state, peer, &headers) {
        let status = if peer.ip().is_loopback() {
            StatusCode::UNAUTHORIZED
        } else {
            status
        };
        return Err(ApiProblem::new(status, wording::TOKEN_REQUIRED));
    }
    let presented = headers
        .get(crate::TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let token = state.token.clone();
    // Dropping a disconnected request must not cancel publication after the atomic write.
    let rotation = tokio::spawn(async move { token.rotate_from(&presented).await })
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e.to_string()).into()));
    match rotation {
        Ok(token) => Ok(Json(json!({"token": token}))),
        Err(crate::token::RotateError::TokenRequired) => Err(ApiProblem::new(
            StatusCode::UNAUTHORIZED,
            wording::TOKEN_REQUIRED,
        )),
        Err(crate::token::RotateError::Io(e)) if e.kind() == std::io::ErrorKind::Unsupported => {
            Err(ApiProblem::conflict(wording::TOKEN_FIXED))
        }
        Err(e) => {
            tracing::error!(error = %e, "the launch token could not be rotated");
            Err(ApiProblem::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                wording::TOKEN_NOT_ROTATED,
            ))
        }
    }
}

// ---- restore (ADR 0122 §5) ----

/// The cold-start restore offer, or `{offer: null}`.
#[utoipa::path(get, path = "/api/v1/restore", tag = "restore",
    responses((status = 200, description = "`{offer: RestoreOffer | null}`", body = Object)))]
pub async fn restore_get(State(state): State<Arc<ApiState>>) -> ApiResult<Json<Value>> {
    let offer = playout(&state)?.restore_offer().await?;
    Ok(Json(json!({"offer": offer})))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RestoreBody {
    /// `true` = Restore (Enter, D-007); `false` = Start clear.
    pub accept: bool,
}

/// Answer the restore prompt.
#[utoipa::path(post, path = "/api/v1/restore", tag = "restore",
    request_body = RestoreBody,
    responses((status = 200, body = RestoreResponse), (status = 404, body = ApiProblem), (status = 422, body = ApiProblem)))]
pub async fn restore_post(
    State(state): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let RestoreBody { accept } = parse_body(&body(b)?)?;
    let handle = playout(&state)?;
    if handle.restore_offer().await?.is_none() {
        return Err(ApiProblem::not_found(wording::NO_RESTORE_OFFER));
    }
    let outcome = RestoreResponse::from(handle.restore(accept).await?);
    Ok(Json(serde_json::to_value(outcome).unwrap_or(Value::Null)))
}
