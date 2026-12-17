//! E2 portable imports; streamed ZIP, bounded folder entries, existing Library validation.
mod artifacts;
mod exports;
use super::{ApiProblem, ApiState, editor_library as common};
use crate::designed::api::{FolderImport, ImportResult, Issue};
use crate::library::PackageVersion;
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Multipart, State},
    http::StatusCode,
};
use serde_json::json;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn router(state: Arc<ApiState>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(import_zip))
        .routes(routes!(import_folder))
        .layer(DefaultBodyLimit::max(super::api_v1::IMPORT_LIMIT))
        .layer(axum::middleware::from_fn(import_length))
        .layer(axum::middleware::from_fn_with_state(
            super::api_v1::IMPORT_LIMIT,
            super::upload_body::drain,
        ))
        .with_state(state.clone())
        .merge(exports::router(state))
}
async fn import_length(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if request
        .headers()
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|n| n > super::api_v1::IMPORT_LIMIT as u64)
    {
        return common::too_large().into_response();
    }
    next.run(request).await
}
fn rejected() -> ApiProblem {
    tracing::info!(operation = "editor import", "package validation refused");
    ApiProblem::invalid(super::problem::wording::IMPORT_FAILED)
        .with_extra("kind", json!("invalid"))
        .with_extra(
            "issues",
            json!([Issue {
                reason_code: "importInvalid".into(),
                reason: super::problem::wording::IMPORT_FAILED.into(),
                r#where: "Package".into(),
                technical: None,
                schema_path: None
            }]),
        )
}
fn multipart_error(e: axum::extract::multipart::MultipartError) -> ApiProblem {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        common::too_large()
    } else {
        rejected()
    }
}
fn import_error(error: anyhow::Error) -> ApiProblem {
    if let Some(issues) = error.downcast_ref::<crate::library::ImportIssues>() {
        tracing::info!(
            operation = "editor import",
            issue_count = issues.0.len(),
            "package validation refused"
        );
        return ApiProblem::invalid(super::problem::wording::IMPORT_FAILED)
            .with_extra("kind", json!("invalid"))
            .with_extra("issues", json!(issues.0));
    }
    rejected()
}
async fn imported(
    state: &ApiState,
    version: PackageVersion,
) -> Result<Json<ImportResult>, ApiProblem> {
    let lib = common::library(state)?;
    let worker = lib.clone();
    let candidate = version.clone();
    let own = tokio::task::spawn_blocking(move || common::designed(&worker, &candidate))
        .await
        .map_err(common::storage)?;
    if let Some((doc, _)) = own {
        let editor = state.editor.as_ref().ok_or_else(common::unavailable)?;
        let existing = editor
            .publications()
            .await
            .map_err(common::editor_error)?
            .into_iter()
            .find(|p| p.document_id == doc.id);
        if !existing
            .as_ref()
            .is_some_and(|p| p.package_hash == version.content_hash)
        {
            let current = match editor.get(doc.id.clone()).await {
                Ok(r) => r,
                Err(crate::editor::EditorError::NotFound) => editor
                    .create(doc.clone())
                    .await
                    .map_err(common::editor_error)?,
                Err(e) => return Err(common::editor_error(e)),
            };
            editor
                .commit(
                    doc.id.clone(),
                    current.revision,
                    doc,
                    version.content_hash.clone(),
                )
                .await
                .map_err(common::editor_error)?;
        }
    }
    let hash = version.content_hash.clone();
    let worker = lib.clone();
    let id = tokio::task::spawn_blocking(move || worker.graphic_id_of(&hash))
        .await
        .map_err(common::storage)?
        .map_err(common::storage)?
        .ok_or_else(common::missing)?;
    let row = common::row(state, common::entry(&lib, &id.to_string()).await?).await?;
    let issues = match &row {
        crate::designed::api::LibraryRow::Designed { warnings, .. }
        | crate::designed::api::LibraryRow::Coded { warnings, .. } => warnings.clone(),
    };
    tracing::info!(operation = "editor import", "package import finished");
    Ok(Json(ImportResult {
        rows: vec![row],
        issues,
    }))
}
#[utoipa::path(post,path="/api/v1/editor/import/zip",tag="editor",request_body(content=Vec<u8>,content_type="multipart/form-data",description="One binary file part"),responses((status=200,description="ImportResult",body=Object),(status=422,body=ApiProblem),(status=413,body=ApiProblem)))]
async fn import_zip(
    State(state): State<Arc<ApiState>>,
    multipart: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Result<Json<ImportResult>, ApiProblem> {
    let lib = common::library(&state)?;
    let _guard = lib.editor_writes.lock().await;
    let mut multipart = multipart.map_err(|_| rejected())?;
    let mut upload = None;
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() != Some("file") || upload.is_some() {
            return Err(rejected());
        }
        let worker = lib.clone();
        let staged = tokio::task::spawn_blocking(move || worker.stage_upload())
            .await
            .map_err(common::storage)?
            .map_err(common::storage)?;
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(staged.path())
            .await
            .map_err(common::storage)?;
        let mut received = 0usize;
        while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
            received = received
                .checked_add(chunk.len())
                .ok_or_else(common::too_large)?;
            if received > super::api_v1::IMPORT_LIMIT {
                return Err(common::too_large());
            }
            file.write_all(&chunk).await.map_err(common::storage)?;
        }
        file.flush().await.map_err(common::storage)?;
        drop(file);
        upload = Some(staged);
    }
    let upload = upload.ok_or_else(rejected)?;
    let worker = lib.clone();
    let result = tokio::task::spawn_blocking(move || {
        let r = worker.import_zip(upload.path());
        drop(upload);
        r
    })
    .await
    .map_err(common::storage)?
    .map_err(import_error)?;
    imported(&state, result).await
}
#[utoipa::path(post,path="/api/v1/editor/import/folder",tag="editor",request_body(content=Object,description="FolderImport portable entries, never a host path"),responses((status=200,description="ImportResult",body=Object),(status=422,body=ApiProblem),(status=413,body=ApiProblem)))]
async fn import_folder(
    State(state): State<Arc<ApiState>>,
    bytes: Result<Bytes, axum::extract::rejection::BytesRejection>,
) -> Result<Json<ImportResult>, ApiProblem> {
    let bytes = bytes.map_err(|_| common::too_large())?;
    let FolderImport::Folder { files } = common::parse(bytes).await.map_err(|_| rejected())?;
    let lib = common::library(&state)?;
    let _guard = lib.editor_writes.lock().await;
    let worker = lib.clone();
    let version = tokio::task::spawn_blocking(move || worker.import_portable_files(files))
        .await
        .map_err(common::storage)?
        .map_err(import_error)?;
    imported(&state, version).await
}
