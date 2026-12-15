//! Frozen Coded transport routes; no design document, publication or program action.
use super::*;
use crate::designed::api::{PreviewCommand, PreviewIdentity};
use std::sync::Arc;

#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/load-coded", tag = "editor", params(("leaseId" = String, Path)), request_body(content = Object, description = "PreviewCommand:loadCoded"), responses((status = 200, description = "PreviewStatus", body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn load(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(lease): Path<String>,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let command: PreviewCommand = parse(bytes).await?;
    lease_of(&command, &lease)?;
    let PreviewCommand::LoadCoded {
        lease_id,
        document_revision,
        request_id,
        edit_sequence,
        graphic_id,
        graphic_version,
        metadata,
    } = command
    else {
        return Err(problem(EditorError::Invalid));
    };
    let permit = super::transport::load_permit()?;
    let library = state
        .library
        .clone()
        .ok_or_else(|| problem(EditorError::Unavailable))?;
    let draft = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        crate::editor::preview::CodedDraft::build(
            &library,
            &graphic_id,
            &graphic_version,
            document_revision,
            *metadata,
        )
    })
    .await
    .map_err(|_| problem(EditorError::Unavailable))?
    .map_err(preview_problem)?;
    let preview = preview(&state)?;
    let status = preview
        .load_coded(
            PreviewIdentity {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
            },
            draft,
        )
        .await
        .map_err(preview_problem)?;
    Ok(identity_status(status, &preview))
}
#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/play-coded", tag = "editor", params(("leaseId" = String, Path)), request_body(content = Object, description = "PreviewCommand:playCoded"), responses((status = 200, description = "PreviewStatus after action result and identified paint", body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
pub(super) async fn play(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(lease): Path<String>,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let command: PreviewCommand = parse(bytes).await?;
    lease_of(&command, &lease)?;
    if !matches!(command, PreviewCommand::PlayCoded { .. }) {
        return Err(problem(EditorError::Invalid));
    }
    let preview = preview(&state)?;
    Ok(identity_status(
        preview.play_coded(command).await.map_err(preview_problem)?,
        &preview,
    ))
}
