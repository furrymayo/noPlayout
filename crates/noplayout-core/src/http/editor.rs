//! Editor document routes. Mount once with the engine's shared EditorHandle INSIDE the existing
//! user gate. No independent listener, capability or token policy. Only implemented operations
//! are advertised; save/export/preview are withheld until their real backends exist.
use super::ApiProblem;
use crate::designed::{
    MAX_DOCUMENT_BYTES,
    api::{Deleted, DocumentCreate, DocumentResource, NameRequest},
};
use crate::editor::{EditorError, EditorHandle};
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use serde_json::json;
use utoipa_axum::{router::OpenApiRouter, routes};

pub const BODY_LIMIT: usize = MAX_DOCUMENT_BYTES + 1024;
mod capture;
mod coded;
mod controls;
mod transport;

/// Renderer-readable only on `private_router` (ADR 0156 D14). The actor checks the live
/// lease deadline and exact immutable inventory on every read, including cached URL retries.
pub(super) async fn draft_asset(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path((lease, hash, key)): Path<(String, String, String)>,
) -> Response {
    #[cfg(noplayout_m5_identity)]
    let identity_manifest = if key == crate::editor::package::MAIN_FILE {
        match &state.preview {
            Some(preview) => {
                preview
                    .draft_asset(
                        lease.clone(),
                        hash.clone(),
                        crate::editor::package::MANIFEST_FILE.into(),
                    )
                    .await
            }
            None => None,
        }
    } else {
        None
    };
    let asset = match &state.preview {
        Some(preview) => preview.draft_asset(lease, hash, key).await,
        None => None,
    };
    match asset {
        Some(asset) => {
            #[cfg(noplayout_m5_identity)]
            let asset = if let Some(manifest) = identity_manifest {
                match crate::m5_identity::runtime::draft_module(
                    state.library.as_ref(),
                    &manifest.bytes,
                    asset.bytes.to_vec(),
                ) {
                    Ok(bytes) => crate::editor::drafts::Asset {
                        bytes: bytes.into(),
                        content_type: asset.content_type,
                    },
                    Err(reason) => {
                        tracing::error!(%reason, "private identity injection refused");
                        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                    }
                }
            } else {
                asset
            };
            (
                [
                    (header::CACHE_CONTROL, "no-store"),
                    (header::CONTENT_TYPE, asset.content_type),
                ],
                asset.bytes,
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")]).into_response(),
    }
}
/// WORDING: placeholders pending Usopp; never raw schema/OS errors in user titles.
pub mod wording {
    pub const INVALID: &str = "This graphic has invalid settings.";
    pub const MISSING: &str = "This graphic couldn't be found.";
    pub const CONFLICT: &str = "This graphic changed in another window.";
    pub const PRECONDITION: &str = "Reload this graphic before changing it.";
    pub const STORAGE: &str = "This graphic couldn't be saved.";
    pub const BUSY: &str = "The editor is busy. Try again.";
    pub const DURABILITY: &str =
        "The change was saved, but storage hasn't confirmed it. Reload this graphic.";
    pub const UNAVAILABLE: &str = "The editor isn't available. Try again.";
    pub const REJECTED: &str = "This graphic can't be published yet.";
    pub const PREVIEW_UNAVAILABLE: &str = "Preview isn't available. Try again.";
    pub const REFERENCE_NOT_PNG: &str =
        "This reference image couldn't be used. Try another image or video still.";
    pub const REFERENCE_TOO_LARGE: &str = "This reference image is too large: over 16 MB once saved as PNG. Use a smaller image, or one at the output size.";
    pub const REFERENCE_FULL: &str =
        "This reference image is too large to store. Use a smaller image.";
    pub const REFERENCE_MISSING: &str = "This reference image is no longer stored. noPlayout clears older references to make room. Choose it again.";
}
fn problem(error: EditorError) -> ApiProblem {
    match error {
        EditorError::NotFound => {
            ApiProblem::not_found(wording::MISSING).with_extra("kind", json!("notFound"))
        }
        EditorError::Conflict { current_revision } => ApiProblem::conflict(wording::CONFLICT)
            .with_extra("kind", json!("conflict"))
            .with_extra("currentRevision", json!(current_revision)),
        EditorError::Invalid => {
            ApiProblem::invalid(wording::INVALID).with_extra("kind", json!("invalid"))
        }
        EditorError::Busy => {
            ApiProblem::unavailable(wording::BUSY).with_extra("kind", json!("busy"))
        }
        EditorError::Unavailable | EditorError::PublicationUnavailable => {
            ApiProblem::unavailable(wording::UNAVAILABLE).with_extra("kind", json!("unavailable"))
        }
        EditorError::Storage => {
            ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::STORAGE)
                .with_extra("kind", json!("storage"))
        }
        EditorError::Durability { current_revision } => {
            ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::DURABILITY)
                .with_extra("kind", json!("durability"))
                .with_extra("committed", json!(true))
                .with_extra("currentRevision", json!(current_revision))
        }
    }
}
fn revision(headers: &HeaderMap) -> Result<u64, ApiProblem> {
    let mut values = headers.get_all(header::IF_MATCH).iter();
    let value = values
        .next()
        .ok_or_else(|| ApiProblem::new(StatusCode::PRECONDITION_REQUIRED, wording::PRECONDITION))?;
    if values.next().is_some() {
        return Err(problem(EditorError::Invalid));
    }
    let value = value.to_str().map_err(|_| problem(EditorError::Invalid))?;
    let decimal = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .ok_or_else(|| problem(EditorError::Invalid))?;
    if decimal.is_empty() || !decimal.bytes().all(|b| b.is_ascii_digit()) {
        return Err(problem(EditorError::Invalid));
    }
    decimal.parse().map_err(|_| problem(EditorError::Invalid))
}
async fn parse<T: DeserializeOwned + Send + 'static>(bytes: Bytes) -> Result<T, ApiProblem> {
    tokio::task::spawn_blocking(move || {
        serde_json::from_slice(&bytes).map_err(|_| problem(EditorError::Invalid))
    })
    .await
    .map_err(|_| problem(EditorError::Unavailable))?
}
fn resource(status: StatusCode, resource: DocumentResource) -> Response {
    (
        status,
        [(header::ETAG, format!("\"{}\"", resource.revision))],
        Json(resource),
    )
        .into_response()
}
pub fn router(handle: EditorHandle) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list, create))
        .routes(routes!(get, delete))
        .routes(routes!(duplicate))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn(buffer))
        .with_state(handle)
}
async fn buffer(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let (parts, body) = request.into_parts();
    match axum::body::to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => {
            next.run(axum::extract::Request::from_parts(
                parts,
                axum::body::Body::from(bytes),
            ))
            .await
        }
        Err(_) => {
            tracing::info!(operation = "editor request body", "editor body refused");
            ApiProblem::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                super::problem::wording::BODY_TOO_LARGE,
            )
            .into_response()
        }
    }
}
#[utoipa::path(get, path = "/api/v1/editor/documents", tag = "editor", responses((status = 200, description = "Private and published authoring documents (DocumentRow[])", body = Vec<Object>), (status = 503, body = ApiProblem)))]
async fn list(State(handle): State<EditorHandle>) -> Result<impl IntoResponse, ApiProblem> {
    Ok(Json(handle.list().await.map_err(problem)?))
}
#[utoipa::path(post, path = "/api/v1/editor/documents", tag = "editor", request_body = Object, responses((status = 201, description = "Private revision zero DocumentResource, ETag header", body = Object), (status = 422, body = ApiProblem), (status = 409, body = ApiProblem)))]
async fn create(State(handle): State<EditorHandle>, bytes: Bytes) -> Result<Response, ApiProblem> {
    let candidate: DocumentCreate = parse(bytes).await?;
    Ok(resource(
        StatusCode::CREATED,
        handle.create(candidate.document).await.map_err(problem)?,
    ))
}
#[utoipa::path(get, path = "/api/v1/editor/documents/{id}", tag = "editor", params(("id" = String, Path, description = "Portable document id")), responses((status = 200, description = "DocumentResource, ETag header", body = Object), (status = 404, body = ApiProblem)))]
async fn get(
    State(handle): State<EditorHandle>,
    Path(id): Path<String>,
) -> Result<Response, ApiProblem> {
    Ok(resource(
        StatusCode::OK,
        handle.get(id).await.map_err(problem)?,
    ))
}
#[utoipa::path(post, path = "/api/v1/editor/documents/{id}/duplicate", tag = "editor", params(("id" = String, Path), ("If-Match" = String, Header, description = "Quoted decimal base revision")), request_body = Object, responses((status = 201, description = "New private DocumentResource, ETag header", body = Object), (status = 428, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, body = ApiProblem)))]
async fn duplicate(
    State(handle): State<EditorHandle>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let revision = revision(&headers)?;
    let name: NameRequest = parse(bytes).await?;
    Ok(resource(
        StatusCode::CREATED,
        handle
            .duplicate(id, revision, name.name)
            .await
            .map_err(problem)?,
    ))
}
#[utoipa::path(delete, path = "/api/v1/editor/documents/{id}", tag = "editor", params(("id" = String, Path), ("If-Match" = String, Header, description = "Quoted decimal base revision")), responses((status = 200, description = "Deleted document id", body = Object), (status = 428, body = ApiProblem), (status = 409, body = ApiProblem)))]
async fn delete(
    State(handle): State<EditorHandle>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiProblem> {
    handle
        .delete(id.clone(), revision(&headers)?)
        .await
        .map_err(problem)?;
    Ok(Json(Deleted { id }))
}

/// Save = publish (ADR 0146 §3–4, ADR 0159): `PUT /documents/{id}` with `If-Match`. Mounted
/// only when the engine built a [`crate::editor::save::Saver`] (library + editor store).
pub fn save_router(available: bool) -> OpenApiRouter<std::sync::Arc<super::ApiState>> {
    if !available {
        return OpenApiRouter::new();
    }
    OpenApiRouter::new()
        .routes(routes!(save))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn(buffer))
}
fn save_problem(error: crate::editor::save::SaveError) -> ApiProblem {
    use crate::editor::save::SaveError;
    match error {
        SaveError::Editor(e) => problem(e),
        SaveError::Rejected { checklist, issues } => ApiProblem::invalid(wording::REJECTED)
            .with_extra("kind", json!("rejected"))
            .with_extra("checklist", json!(checklist))
            .with_extra("issues", json!(issues)),
        SaveError::Publish(technical) => {
            tracing::warn!(error = %technical, "save: library refused the built package");
            ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::STORAGE)
                .with_extra("kind", json!("storage"))
        }
    }
}
#[utoipa::path(put, path = "/api/v1/editor/documents/{id}", tag = "editor", params(("id" = String, Path, description = "Portable document id"), ("If-Match" = String, Header, description = "Quoted decimal base revision")), request_body(content = Object, description = "The whole Document candidate"), responses((status = 200, description = "Saved and published DocumentResource (revision base+1), ETag header", body = Object), (status = 428, body = ApiProblem), (status = 409, body = ApiProblem), (status = 422, description = "Invalid document, or rejected with checklist + issues", body = ApiProblem), (status = 404, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn save(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let saver = state
        .saver
        .clone()
        .ok_or_else(|| problem(EditorError::Unavailable))?;
    let revision = revision(&headers)?;
    let candidate: crate::designed::Document = parse(bytes).await?;
    let saved = saver
        .save(id, revision, candidate)
        .await
        .map_err(save_problem)?;
    tracing::info!(
        document = %saved.resource.id,
        revision = saved.resource.revision,
        package = %saved.package_hash,
        repinned = saved.repinned_items.len(),
        "document saved and published"
    );
    Ok(resource(StatusCode::OK, saved.resource))
}

/// The editor preview lease lifecycle (ADR 0145 §2, §12) on the frozen `previewStart` /
/// `previewState` / `previewRenew` / `previewStop` entries. Mounted only when the engine
/// runs the preview supervisor. Load and exact credit-driven frames use the real editor role.
/// Capture/Save share its isolated renderer; no program renderer or new capability is used.
pub fn preview_router(available: bool) -> OpenApiRouter<std::sync::Arc<super::ApiState>> {
    if !available {
        return OpenApiRouter::new();
    }
    OpenApiRouter::new()
        .routes(routes!(preview_start))
        .routes(routes!(preview_state))
        .routes(routes!(preview_renew))
        .routes(routes!(preview_stop))
        .routes(routes!(transport::load))
        .routes(routes!(transport::frames))
        .routes(routes!(controls::seek))
        .routes(routes!(controls::play))
        .routes(routes!(controls::pause))
        .routes(routes!(controls::looping))
        .routes(routes!(controls::data))
        .routes(routes!(controls::presentation))
        .routes(routes!(coded::load))
        .routes(routes!(coded::play))
        .routes(routes!(capture::capture))
        .routes(routes!(capture::capture_current))
        .routes(routes!(capture::download))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn(buffer))
}
fn preview_problem(error: crate::editor::preview::PreviewError) -> ApiProblem {
    use crate::editor::preview::{PreviewError, wording as pw};
    match error {
        PreviewError::Stale => {
            ApiProblem::conflict(wording::CONFLICT).with_extra("kind", json!("conflict"))
        }
        PreviewError::Invalid => {
            ApiProblem::invalid(wording::INVALID).with_extra("kind", json!("invalid"))
        }
        PreviewError::LeaseHeld => {
            ApiProblem::conflict(pw::LEASE_HELD).with_extra("kind", json!("leaseHeld"))
        }
        PreviewError::LeaseGone => {
            ApiProblem::not_found(pw::LEASE_GONE).with_extra("kind", json!("leaseGone"))
        }
        PreviewError::Unavailable => ApiProblem::unavailable(wording::PREVIEW_UNAVAILABLE)
            .with_extra("kind", json!("unavailable")),
    }
}
fn preview(state: &super::ApiState) -> Result<crate::editor::preview::PreviewHandle, ApiProblem> {
    state
        .preview
        .clone()
        .ok_or_else(|| preview_problem(crate::editor::preview::PreviewError::Unavailable))
}
fn preview_status(status: crate::designed::api::PreviewStatus) -> Response {
    (StatusCode::OK, axum::Json(status)).into_response()
}
fn identity_status(
    status: crate::designed::api::PreviewStatus,
    _preview: &crate::editor::preview::PreviewHandle,
) -> Response {
    #[cfg(noplayout_m5_identity)]
    {
        let mut value = serde_json::to_value(status).expect("preview status");
        let action = value["leaseId"]
            .as_str()
            .and_then(|lease| _preview.sessions().m5_identity_action(lease));
        value["m5IdentityAction"] = json!(action);
        (StatusCode::OK, axum::Json(value)).into_response()
    }
    #[cfg(not(noplayout_m5_identity))]
    preview_status(status)
}
/// The body's `leaseId` must be the path's: a stale body never drives another lease.
fn lease_of(command: &crate::designed::api::PreviewCommand, path: &str) -> Result<(), ApiProblem> {
    use crate::designed::api::PreviewCommand as C;
    let id = match command {
        C::LoadCoded { lease_id, .. }
        | C::PlayCoded { lease_id, .. }
        | C::CaptureCurrent { lease_id, .. }
        | C::Load { lease_id, .. }
        | C::Seek { lease_id, .. }
        | C::Play { lease_id, .. }
        | C::Pause { lease_id, .. }
        | C::Loop { lease_id, .. }
        | C::SetData { lease_id, .. }
        | C::SetPresentation { lease_id, .. }
        | C::Capture { lease_id, .. }
        | C::Renew { lease_id, .. }
        | C::Stop { lease_id, .. } => lease_id,
    };
    if id == path {
        Ok(())
    } else {
        Err(ApiProblem::invalid(wording::INVALID).with_extra("kind", json!("invalid")))
    }
}
#[utoipa::path(post, path = "/api/v1/editor/preview/leases", tag = "editor", request_body(content = Object, description = "PreviewStart"), responses((status = 200, description = "PreviewStatus (starting)", body = Object), (status = 409, description = "another view holds the preview lease", body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn preview_start(
    State(state): State<std::sync::Arc<super::ApiState>>,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let preview = preview(&state)?;
    let start: crate::designed::api::PreviewStart = parse(bytes).await?;
    let status = preview
        .start_preview(start)
        .await
        .map_err(preview_problem)?;
    Ok(preview_status(status))
}
#[utoipa::path(get, path = "/api/v1/editor/preview/leases/{leaseId}", tag = "editor", params(("leaseId" = String, Path, description = "Lease id")), responses((status = 200, description = "PreviewStatus", body = Object), (status = 404, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn preview_state(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path(lease_id): Path<String>,
) -> Result<Response, ApiProblem> {
    let preview = preview(&state)?;
    let status = preview.state(lease_id).await.map_err(preview_problem)?;
    Ok(identity_status(status, &preview))
}
#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/renew", tag = "editor", params(("leaseId" = String, Path, description = "Lease id")), request_body(content = Object, description = "PreviewCommand:renew"), responses((status = 200, description = "PreviewStatus", body = Object), (status = 404, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn preview_renew(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path(lease_id): Path<String>,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let preview = preview(&state)?;
    let command: crate::designed::api::PreviewCommand = parse(bytes).await?;
    lease_of(&command, &lease_id)?;
    if !matches!(command, crate::designed::api::PreviewCommand::Renew { .. }) {
        return Err(ApiProblem::invalid(wording::INVALID).with_extra("kind", json!("invalid")));
    }
    let status = preview.renew(lease_id).await.map_err(preview_problem)?;
    Ok(preview_status(status))
}
#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/stop", tag = "editor", params(("leaseId" = String, Path, description = "Lease id")), request_body(content = Object, description = "PreviewCommand:stop"), responses((status = 200, description = "PreviewStatus (stopped)", body = Object), (status = 404, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn preview_stop(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path(lease_id): Path<String>,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let preview = preview(&state)?;
    let command: crate::designed::api::PreviewCommand = parse(bytes).await?;
    lease_of(&command, &lease_id)?;
    if !matches!(command, crate::designed::api::PreviewCommand::Stop { .. }) {
        return Err(ApiProblem::invalid(wording::INVALID).with_extra("kind", json!("invalid")));
    }
    let status = preview.stop(lease_id).await.map_err(preview_problem)?;
    Ok(preview_status(status))
}

/// The read-only link-impact route (UI.md §3.6, ADR 0157). It needs the open show and the
/// library as well as the editor store, so it carries the shared `ApiState`.
pub fn impact_router() -> OpenApiRouter<std::sync::Arc<super::ApiState>> {
    OpenApiRouter::new()
        .routes(routes!(link_impact))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(axum::middleware::from_fn(buffer))
}
#[utoipa::path(post, path = "/api/v1/editor/documents/{id}/link-impact", tag = "editor", params(("id" = String, Path, description = "Portable document id")), request_body(content = Object, description = "LinkImpactRequest: { draft: Document }"), responses((status = 200, description = "LinkImpact: the open show's links on this graphic and which the draft would stop (machine codes only)", body = Object), (status = 404, body = ApiProblem), (status = 422, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn link_impact(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path(id): Path<String>,
    bytes: Bytes,
) -> Result<Json<crate::editor::links::LinkImpact>, ApiProblem> {
    use crate::editor::links::{LinkImpactRequest, inspect};
    let handle = state
        .editor
        .clone()
        .ok_or_else(|| problem(EditorError::Unavailable))?;
    let request: LinkImpactRequest = parse(bytes).await?;
    if request.draft.validate().is_err() {
        return Err(problem(EditorError::Invalid));
    }
    let saved = handle.get(id).await.map_err(problem)?;
    // No playout service yet, or no library: nothing can link this graphic.
    let Some(playout) = state.playout.get().cloned() else {
        return Ok(Json(inspect(
            &saved.document,
            &request.draft,
            None,
            &[],
            &[],
        )));
    };
    let show = playout
        .document()
        .await
        .map_err(|_| problem(EditorError::Unavailable))?;
    // Rundown items name a library graphic by its stable id; a published Designed document is
    // the library graphic whose manifest id is the document id.
    let graphic_ids: Vec<uuid::Uuid> = match &state.library {
        Some(library) => {
            let library = library.clone();
            let manifest_id = saved.document.id.clone();
            tokio::task::spawn_blocking(move || library.graphics())
                .await
                .map_err(|_| problem(EditorError::Unavailable))?
                .map_err(|_| problem(EditorError::Unavailable))?
                .into_iter()
                .filter(|g| g.manifest_id == manifest_id)
                .map(|g| g.id)
                .collect()
        }
        None => Vec::new(),
    };
    let items: Vec<&crate::show::RundownItem> = show
        .items
        .iter()
        .map(|item| &**item)
        .filter(|item| graphic_ids.contains(&item.graphic.id) && !item.links.is_empty())
        .collect();
    Ok(Json(inspect(
        &saved.document,
        &request.draft,
        Some(show.id),
        &items,
        &show.variables,
    )))
}

/// Editor reference images (ADR 0162 §D4, D4.3) on the frozen `referenceUpload` /
/// `referenceDownload` entries: a contained store beside the document records, never the
/// library's runtime assets, never exported. Mounted only when the engine opened the store.
pub fn reference_router(available: bool) -> OpenApiRouter<std::sync::Arc<super::ApiState>> {
    if !available {
        return OpenApiRouter::new();
    }
    OpenApiRouter::new()
        .routes(routes!(reference_upload))
        .routes(routes!(reference_download))
        .layer(DefaultBodyLimit::max(REFERENCE_BODY_LIMIT))
        .layer(axum::middleware::from_fn_with_state(
            REFERENCE_BODY_LIMIT,
            super::upload_body::drain,
        ))
}
/// The multipart envelope around one reference image.
pub const REFERENCE_BODY_LIMIT: usize = crate::editor::references::MAX_REFERENCE_BYTES + 64 * 1024;
fn reference_problem(error: crate::editor::references::ReferenceError) -> ApiProblem {
    use crate::editor::references::ReferenceError as E;
    match error {
        E::NotPng => {
            ApiProblem::invalid(wording::REFERENCE_NOT_PNG).with_extra("kind", json!("notPng"))
        }
        E::TooLarge => ApiProblem::new(StatusCode::PAYLOAD_TOO_LARGE, wording::REFERENCE_TOO_LARGE)
            .with_extra("kind", json!("tooLarge")),
        E::StoreFull => ApiProblem::new(StatusCode::INSUFFICIENT_STORAGE, wording::REFERENCE_FULL)
            .with_extra("kind", json!("storeFull")),
        E::NotFound => {
            ApiProblem::not_found(wording::REFERENCE_MISSING).with_extra("kind", json!("notFound"))
        }
        E::Storage => ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::STORAGE)
            .with_extra("kind", json!("storage")),
    }
}
fn references(
    state: &super::ApiState,
) -> Result<crate::editor::references::ReferenceStore, ApiProblem> {
    state
        .references
        .clone()
        .ok_or_else(|| problem(EditorError::Unavailable))
}
#[utoipa::path(post, path = "/api/v1/editor/references", tag = "editor", request_body(content = Vec<u8>, content_type = "multipart/form-data", description = "field `file`: one PNG"), responses((status = 200, description = "UploadedAsset {hash, asset}", body = Object), (status = 413, body = ApiProblem), (status = 422, body = ApiProblem), (status = 507, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn reference_upload(
    State(state): State<std::sync::Arc<super::ApiState>>,
    multipart: Result<axum::extract::Multipart, axum::extract::multipart::MultipartRejection>,
) -> Result<Response, ApiProblem> {
    let store = references(&state)?;
    // Not multipart at all (wrong content type, no boundary): a plain problem, never axum's
    // bare text 400.
    let mut multipart = multipart.map_err(|_| {
        ApiProblem::invalid(super::problem::wording::BODY_MISSING_FIELDS)
            .with_extra("kind", json!("invalid"))
    })?;
    let mut file = None;
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(reference_problem(
                    crate::editor::references::ReferenceError::TooLarge,
                ));
            }
            Err(_) => {
                return Err(ApiProblem::invalid(wording::REFERENCE_NOT_PNG)
                    .with_extra("kind", json!("notPng")));
            }
        };
        if field.name() != Some("file") {
            continue;
        }
        let bytes = match field.bytes().await {
            Ok(bytes) => bytes,
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(reference_problem(
                    crate::editor::references::ReferenceError::TooLarge,
                ));
            }
            Err(_) => {
                return Err(ApiProblem::invalid(wording::REFERENCE_NOT_PNG)
                    .with_extra("kind", json!("notPng")));
            }
        };
        file = Some(bytes);
        break;
    }
    let Some(bytes) = file else {
        return Err(
            ApiProblem::invalid(super::problem::wording::BODY_MISSING_FIELDS)
                .with_extra("kind", json!("invalid")),
        );
    };
    let uploaded = tokio::task::spawn_blocking(move || store.put(&bytes))
        .await
        .map_err(|_| problem(EditorError::Unavailable))?
        .map_err(reference_problem)?;
    Ok((StatusCode::OK, Json(uploaded)).into_response())
}
#[utoipa::path(get, path = "/api/v1/editor/references/{hash}", tag = "editor", params(("hash" = String, Path, description = "SHA-256 of the PNG, lowercase hex")), responses((status = 200, description = "The PNG", content_type = "image/png", body = Vec<u8>), (status = 404, body = ApiProblem), (status = 503, body = ApiProblem)))]
async fn reference_download(
    State(state): State<std::sync::Arc<super::ApiState>>,
    Path(hash): Path<String>,
) -> Result<Response, ApiProblem> {
    let store = references(&state)?;
    let key = hash.clone();
    let bytes = tokio::task::spawn_blocking(move || store.get(&key))
        .await
        .map_err(|_| problem(EditorError::Unavailable))?
        .map_err(reference_problem)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/png".to_string()),
            (header::ETAG, format!("\"{hash}\"")),
            // Content-addressed: the bytes behind a hash never change.
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable".to_string(),
            ),
        ],
        bytes,
    )
        .into_response())
}
