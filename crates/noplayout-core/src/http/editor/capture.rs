//! Frozen capture intents and bounded in-memory PNG downloads, behind the existing editor gate.
use super::*;
use crate::designed::api::{CaptureResult, PreviewCommand};
use std::sync::Arc;

#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/capture", tag = "editor", params(("leaseId" = String, Path)), request_body(content = Object, description = "PreviewCommand:capture"), responses((status = 200, description = "CaptureResult", body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn capture(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(lease): Path<String>,
    bytes: Bytes,
) -> Result<Json<CaptureResult>, ApiProblem> {
    apply(&state, &lease, bytes, false).await
}

#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/capture-current", tag = "editor", params(("leaseId" = String, Path)), request_body(content = Object, description = "PreviewCommand:captureCurrent"), responses((status = 200, description = "CaptureResult", body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn capture_current(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(lease): Path<String>,
    bytes: Bytes,
) -> Result<Json<CaptureResult>, ApiProblem> {
    apply(&state, &lease, bytes, true).await
}

async fn apply(
    state: &crate::http::ApiState,
    lease: &str,
    bytes: Bytes,
    current: bool,
) -> Result<Json<CaptureResult>, ApiProblem> {
    let command: PreviewCommand = parse(bytes).await?;
    lease_of(&command, lease)?;
    if !matches!(
        (&command, current),
        (PreviewCommand::Capture { .. }, false) | (PreviewCommand::CaptureCurrent { .. }, true)
    ) {
        return Err(problem(EditorError::Invalid));
    }
    let result = preview(state)?
        .capture(command)
        .await
        .map_err(preview_problem)?;
    Ok(Json(result))
}

#[utoipa::path(get, path = "/api/v1/editor/captures/{captureId}", tag = "editor", params(("captureId" = String, Path)), responses((status = 200, description = "The captured PNG", content_type = "image/png", body = Vec<u8>), (status = 404, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn download(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiProblem> {
    // Opaque lookup only: no part of a caller's id is ever resolved as a filesystem path.
    let bytes = preview(&state)?.capture_asset(id).await.ok_or_else(|| {
        // wording_needed (Usopp): placeholder for an expired/evicted/missing capture.
        ApiProblem::not_found("Capture unavailable.").with_extra("kind", json!("notFound"))
    })?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        bytes,
    )
        .into_response())
}
