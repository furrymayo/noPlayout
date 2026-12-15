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
        ApiProblem::not_found("That capture is no longer available. Captures are kept for a few minutes only. Capture from canvas again.").with_extra("kind", json!("notFound"))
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

#[cfg(test)]
mod wording_tests {
    use super::*;
    #[tokio::test]
    async fn missing_capture_explains_retention_and_how_to_capture_again() {
        use crate::editor::preview::{OsPriority, PreviewConfig, PreviewHandle, SysinfoMeter};
        let root = crate::editor::testing::temp_dir("uf-capture-wording");
        let preview = PreviewHandle::start(
            PreviewConfig::new(root.join("unused-renderer"), root.join("cache")),
            Box::new(SysinfoMeter::default()),
            Arc::new(OsPriority),
            crate::health::HealthState::new(),
        );
        let state = Arc::new(crate::http::ApiState {
            preview: Some(preview.clone()),
            ..Default::default()
        });
        let response = download(State(state), Path("unknown-capture".into()))
            .await
            .unwrap_err()
            .into_response();
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["kind"], "notFound");
        assert_eq!(
            problem["title"],
            "That capture is no longer available. Captures are kept for a few minutes only. Capture from canvas again."
        );
        preview.shutdown().await;
        std::fs::remove_dir_all(root).unwrap();
    }
}
