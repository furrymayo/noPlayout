//! Frozen Designed controls. Per-route discriminants are checked before actor admission.
use super::*;
use crate::designed::api::PreviewCommand;
use std::sync::Arc;

macro_rules! control_route {
    ($handler:ident, $path:literal, $variant:pat) => {
        #[utoipa::path(post, path = $path, tag = "editor", params(("leaseId" = String, Path)), request_body(content = Object, description = "PreviewCommand"), responses((status = 200, description = "PreviewStatus after identified paint", body = Object), (status = 404, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
        pub(super) async fn $handler(
            State(state): State<Arc<crate::http::ApiState>>,
            Path(lease): Path<String>, bytes: Bytes,
        ) -> Result<Response, ApiProblem> {
            let command: PreviewCommand = parse(bytes).await?;
            lease_of(&command, &lease)?;
            if !matches!(&command, $variant) { return Err(problem(EditorError::Invalid)); }
            let preview = preview(&state)?;
            let status = preview.command(command).await.map_err(preview_problem)?;
            Ok(identity_status(status, &preview))
        }
    };
}
control_route!(
    seek,
    "/api/v1/editor/preview/leases/{leaseId}/seek",
    PreviewCommand::Seek { .. }
);
control_route!(
    play,
    "/api/v1/editor/preview/leases/{leaseId}/play",
    PreviewCommand::Play { .. }
);
control_route!(
    pause,
    "/api/v1/editor/preview/leases/{leaseId}/pause",
    PreviewCommand::Pause { .. }
);
control_route!(
    looping,
    "/api/v1/editor/preview/leases/{leaseId}/loop",
    PreviewCommand::Loop { .. }
);
control_route!(
    data,
    "/api/v1/editor/preview/leases/{leaseId}/data",
    PreviewCommand::SetData { .. }
);
control_route!(
    presentation,
    "/api/v1/editor/preview/leases/{leaseId}/presentation",
    PreviewCommand::SetPresentation { .. }
);
