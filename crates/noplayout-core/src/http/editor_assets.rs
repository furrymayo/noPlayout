//! Frozen fonts/assets routes; existing access gate, no system-font enumeration.
use super::{ApiProblem, ApiState, editor_library as common};
use crate::{
    designed::{
        FontRecord,
        api::{FontUpload, UploadedAsset},
    },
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
    let limit = MAX_BYTES + 64 * 1024;
    OpenApiRouter::new()
        .routes(routes!(fonts_list, font_upload))
        .routes(routes!(asset_upload))
        .layer(DefaultBodyLimit::max(limit))
        .layer(axum::middleware::from_fn_with_state(
            limit,
            super::upload_body::drain,
        ))
        .with_state(state)
}
fn root(state: &ApiState) -> Result<std::path::PathBuf, ApiProblem> {
    Ok(state
        .data
        .as_ref()
        .ok_or_else(common::unavailable)?
        .join("editor"))
}
async fn parts(
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
    require_confirmation: bool,
) -> Result<(String, Vec<u8>, bool), ApiProblem> {
    let mut multipart = multipart.map_err(|_| common::invalid("/file"))?;
    let mut output = None;
    let mut confirmation = None;
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() == Some("redistributionConfirmed") && require_confirmation {
            if confirmation.is_some() || field.file_name().is_some() {
                return Err(common::invalid("/redistributionConfirmed"));
            }
            let mut value = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                if value.len() + chunk.len() > 5 {
                    return Err(common::invalid("/redistributionConfirmed"));
                }
                value.extend_from_slice(&chunk);
            }
            confirmation = Some(match value.as_slice() {
                b"true" => true,
                b"false" => false,
                _ => return Err(common::invalid("/redistributionConfirmed")),
            });
            continue;
        }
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
    let (name, bytes) = output.ok_or_else(|| common::invalid("/file"))?;
    let confirmed = if require_confirmation {
        confirmation.ok_or_else(|| common::invalid("/redistributionConfirmed"))?
    } else {
        false
    };
    Ok((name, bytes, confirmed))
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
#[utoipa::path(post,path="/api/v1/editor/fonts",tag="editor",request_body(content=Vec<u8>,content_type="multipart/form-data",description="FontUpload: raw TTF/OTF file and one explicit redistributionConfirmed true/false text part"),responses((status=200,description="FontRecord (unknown licence fails closed)",body=Object),(status=422,body=ApiProblem),(status=413,body=ApiProblem)))]
async fn font_upload(
    State(state): State<Arc<ApiState>>,
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Result<Json<FontRecord>, ApiProblem> {
    let (name, bytes, redistribution_confirmed) = parts(multipart, true).await?;
    let request = FontUpload {
        file: bytes,
        redistribution_confirmed,
    };
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let guard = gate.lock_owned().await;
    let root = root(&state)?;
    let font = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        Uploads::open(&root)?.put_font(&request.file, &name, request.redistribution_confirmed)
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
    let (_, bytes, _) = parts(multipart, false).await?;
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
