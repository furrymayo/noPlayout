//! Frozen fonts/assets routes; existing access gate, no system-font enumeration.
use super::{ApiProblem, ApiState, editor_library as common};
use crate::{
    designed::{FontRecord, api::UploadedAsset},
    editor::uploads::{MAX_BYTES, Uploads},
};
use axum::{
    Json,
    extract::{DefaultBodyLimit, Multipart, State},
    http::StatusCode,
};
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn router(state: Arc<ApiState>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(fonts_list, font_upload))
        .routes(routes!(asset_upload))
        .layer(DefaultBodyLimit::max(MAX_BYTES + 64 * 1024))
        .with_state(state)
}
fn root(state: &ApiState) -> Result<std::path::PathBuf, ApiProblem> {
    Ok(state
        .data
        .as_ref()
        .ok_or_else(common::unavailable)?
        .join("editor"))
}
async fn file(
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Result<(String, Vec<u8>), ApiProblem> {
    let mut multipart = multipart.map_err(|_| common::invalid("/file"))?;
    let mut output = None;
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() != Some("file") || output.is_some() {
            return Err(common::invalid("/file"));
        }
        let filename = field.file_name().unwrap_or_default().to_string();
        if filename.len() > 1024 {
            return Err(common::invalid("/file"));
        }
        let bytes = field.bytes().await.map_err(multipart_error)?;
        if bytes.len() > MAX_BYTES {
            return Err(common::too_large());
        }
        output = Some((filename, bytes.to_vec()));
    }
    output.ok_or_else(|| common::invalid("/file"))
}
fn multipart_error(e: axum::extract::multipart::MultipartError) -> ApiProblem {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        common::too_large()
    } else {
        common::invalid("/file")
    }
}
#[utoipa::path(get,path="/api/v1/editor/fonts",tag="editor",responses((status=200,description="FontRecord[]",body=Vec<Object>),(status=503,body=ApiProblem)))]
async fn fonts_list(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<Vec<FontRecord>>, ApiProblem> {
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let guard = gate.lock_owned().await;
    let root = root(&state)?;
    let fonts = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        Uploads::open(&root)?.list_fonts()
    })
    .await
    .map_err(common::storage)?
    .map_err(common::storage)?;
    Ok(Json(fonts))
}
#[utoipa::path(post,path="/api/v1/editor/fonts",tag="editor",request_body(content=Vec<u8>,content_type="multipart/form-data",description="One raw TTF/OTF file part"),responses((status=200,description="FontRecord (unknown licence fails closed)",body=Object),(status=422,body=ApiProblem),(status=413,body=ApiProblem)))]
async fn font_upload(
    State(state): State<Arc<ApiState>>,
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Result<Json<FontRecord>, ApiProblem> {
    let (name, bytes) = file(multipart).await?;
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let guard = gate.lock_owned().await;
    let root = root(&state)?;
    let font = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        Uploads::open(&root)?.put_font(&bytes, &name)
    })
    .await
    .map_err(common::storage)?
    .map_err(|_| {
        tracing::info!(operation = "editor font upload", "font refused");
        common::invalid("/file")
    })?;
    Ok(Json(font))
}
#[utoipa::path(post,path="/api/v1/editor/assets",tag="editor",request_body(content=Vec<u8>,content_type="multipart/form-data",description="One bounded PNG file part"),responses((status=200,description="UploadedAsset",body=Object),(status=422,body=ApiProblem),(status=413,body=ApiProblem)))]
async fn asset_upload(
    State(state): State<Arc<ApiState>>,
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Result<Json<UploadedAsset>, ApiProblem> {
    let (_, bytes) = file(multipart).await?;
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let guard = gate.lock_owned().await;
    let root = root(&state)?;
    let asset = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        Uploads::open(&root)?.put_image(&bytes)
    })
    .await
    .map_err(common::storage)?
    .map_err(|_| {
        tracing::info!(operation = "editor asset upload", "image refused");
        common::invalid("/file")
    })?;
    Ok(Json(asset))
}
