//! Frozen S1 variable and link contracts (ADR 0172). Registered in the ordinary gated router.
use super::wording;
use super::{ApiProblem, ApiResult, ApiState, body, playout};
use crate::playout::{VariableAdded, VariableDeleted, VariableView, VariablesResponse};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::StatusCode,
};
use noplayout_datasource::{LinkFormat, VariableDraft, VariablePatch};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

fn parse_optional<T: serde::de::DeserializeOwned>(bytes: &Bytes) -> ApiResult<Option<T>> {
    if bytes.is_empty() {
        Ok(None)
    } else {
        parse(bytes).map(Some)
    }
}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VariableSetBody {
    pub value: Value,
}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VariableAddBody {
    pub by: i64,
}
#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VariableResetBody {
    #[serde(default)]
    pub to: usize,
}
#[derive(Debug, Default, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EmptyBody {}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemLinkBody {
    pub variable_id: Uuid,
    pub format: Option<LinkFormat>,
}
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HiddenActionsBody {
    pub action_ids: Vec<String>,
}
fn parse<T: serde::de::DeserializeOwned>(bytes: &Bytes) -> ApiResult<T> {
    serde_json::from_slice(bytes).map_err(|e| {
        tracing::info!(reason=%e,"variable request body refused");
        if e.is_data() {
            ApiProblem::invalid(wording::BODY_MISSING_FIELDS)
        } else {
            ApiProblem::new(StatusCode::BAD_REQUEST, wording::BODY_NOT_JSON)
        }
    })
}
#[utoipa::path(get,path="/api/v1/variables",tag="variables",responses((status=200,body=VariablesResponse),(status=409,body=ApiProblem)))]
pub(super) async fn variables_get(
    State(s): State<Arc<ApiState>>,
) -> ApiResult<Json<VariablesResponse>> {
    Ok(Json(playout(&s)?.variables().await?))
}
#[utoipa::path(post,path="/api/v1/variables",tag="variables",request_body=VariableDraft,responses((status=201,body=VariableView),(status=400,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_create(
    State(s): State<Arc<ApiState>>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<(StatusCode, Json<VariableView>)> {
    let draft = parse(&body(b)?)?;
    Ok((
        StatusCode::CREATED,
        Json(playout(&s)?.variable_create(draft).await?),
    ))
}
#[utoipa::path(patch,path="/api/v1/variables/{remoteName}",tag="variables",params(("remoteName"=String,Path,description="Stable remote name, unchanged by a display-name rename")),request_body=VariablePatch,responses((status=200,body=VariableView),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_update(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<VariableView>> {
    let patch = parse(&body(b)?)?;
    Ok(Json(playout(&s)?.variable_update(&remote, patch).await?))
}
#[utoipa::path(delete,path="/api/v1/variables/{remoteName}",tag="variables",params(("remoteName"=String,Path)),responses((status=200,body=VariableDeleted),(status=404,body=ApiProblem),(status=409,body=ApiProblem)))]
pub(super) async fn variables_delete(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
) -> ApiResult<Json<VariableDeleted>> {
    Ok(Json(playout(&s)?.variable_delete(&remote).await?))
}
#[utoipa::path(post,path="/api/v1/variables/{remoteName}/set",tag="variables",params(("remoteName"=String,Path)),request_body=VariableSetBody,responses((status=200,body=VariableView),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_set(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<VariableView>> {
    let p: VariableSetBody = parse(&body(b)?)?;
    Ok(Json(playout(&s)?.variable_set(&remote, p.value).await?))
}
#[utoipa::path(post,path="/api/v1/variables/{remoteName}/add",tag="variables",params(("remoteName"=String,Path)),request_body=VariableAddBody,responses((status=200,body=VariableAdded),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_add(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<VariableAdded>> {
    let p: VariableAddBody = parse(&body(b)?)?;
    Ok(Json(playout(&s)?.variable_add(&remote, p.by).await?))
}
#[utoipa::path(post,path="/api/v1/variables/{remoteName}/start",tag="variables",params(("remoteName"=String,Path)),request_body=Option<EmptyBody>,responses((status=200,body=VariableView),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_start(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<VariableView>> {
    let _: Option<EmptyBody> = parse_optional(&body(b)?)?;
    Ok(Json(playout(&s)?.variable_start(&remote).await?))
}
#[utoipa::path(post,path="/api/v1/variables/{remoteName}/stop",tag="variables",params(("remoteName"=String,Path)),request_body=Option<EmptyBody>,responses((status=200,body=VariableView),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_stop(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<VariableView>> {
    let _: Option<EmptyBody> = parse_optional(&body(b)?)?;
    Ok(Json(playout(&s)?.variable_stop(&remote).await?))
}
#[utoipa::path(post,path="/api/v1/variables/{remoteName}/reset",tag="variables",params(("remoteName"=String,Path)),request_body=Option<VariableResetBody>,responses((status=200,body=VariableView),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn variables_reset(
    State(s): State<Arc<ApiState>>,
    Path(remote): Path<String>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<VariableView>> {
    let p: VariableResetBody = parse_optional(&body(b)?)?.unwrap_or_default();
    Ok(Json(playout(&s)?.variable_reset(&remote, p.to).await?))
}
#[utoipa::path(post,path="/api/v1/variables/reset-all",tag="variables",responses((status=200,body=VariablesResponse),(status=409,body=ApiProblem)))]
pub(super) async fn variables_reset_all(
    State(s): State<Arc<ApiState>>,
) -> ApiResult<Json<VariablesResponse>> {
    Ok(Json(playout(&s)?.variables_reset_all().await?))
}

#[utoipa::path(put,path="/api/v1/rundown/items/{itemId}/links/{fieldKey}",tag="variables",description="fieldKey is a percent-encoded top-level schema key; decode exactly once as UTF-8. Encode reserved characters, including slash and percent, as %2F and %25. No dotted or JSON-pointer traversal.",params(("itemId"=Uuid,Path),("fieldKey"=String,Path)),request_body=ItemLinkBody,responses((status=200,body=crate::show::Change),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn item_link_put(
    State(s): State<Arc<ApiState>>,
    Path((item, key)): Path<(Uuid, String)>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<crate::show::Change>> {
    let p: ItemLinkBody = parse(&body(b)?)?;
    Ok(Json(
        playout(&s)?
            .item_link_put(item, &key, p.variable_id, p.format)
            .await?,
    ))
}
#[utoipa::path(delete,path="/api/v1/rundown/items/{itemId}/links/{fieldKey}",tag="variables",description="fieldKey is a percent-encoded top-level schema key, decoded exactly once as UTF-8; encode slash as %2F and percent as %25. No dotted or JSON-pointer traversal. Unlink keeps the resolved value typed.",params(("itemId"=Uuid,Path),("fieldKey"=String,Path)),responses((status=200,body=crate::show::Change),(status=404,body=ApiProblem),(status=409,body=ApiProblem)))]
pub(super) async fn item_link_delete(
    State(s): State<Arc<ApiState>>,
    Path((item, key)): Path<(Uuid, String)>,
) -> ApiResult<Json<crate::show::Change>> {
    Ok(Json(playout(&s)?.item_link_delete(item, &key).await?))
}
#[utoipa::path(put,path="/api/v1/rundown/items/{itemId}/hidden-actions",tag="variables",params(("itemId"=Uuid,Path)),request_body=HiddenActionsBody,responses((status=200,body=crate::show::Change),(status=400,body=ApiProblem),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem)))]
pub(super) async fn item_hidden_actions(
    State(s): State<Arc<ApiState>>,
    Path(item): Path<Uuid>,
    b: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<crate::show::Change>> {
    let p: HiddenActionsBody = parse(&body(b)?)?;
    Ok(Json(
        playout(&s)?.item_hidden_actions(item, p.action_ids).await?,
    ))
}
