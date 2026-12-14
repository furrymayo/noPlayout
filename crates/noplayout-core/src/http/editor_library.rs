//! Frozen editor library routes. No new listener, role, credential or native capability.
use super::editor::wording;
use super::{ApiProblem, ApiState};
use crate::designed::{Document, api::*};
use crate::editor::{EditorError, package};
use crate::library::{GraphicEntry, Library, PackageVersion};
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::Arc;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn router(state: Arc<ApiState>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(rename_document))
        .routes(routes!(duplicate, rename, delete, metadata, location))
        .layer(DefaultBodyLimit::max(super::editor::BODY_LIMIT))
        .layer(axum::middleware::from_fn(buffer))
        .with_state(state)
}
pub(crate) async fn buffer(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let (parts, body) = request.into_parts();
    match axum::body::to_bytes(body, super::editor::BODY_LIMIT).await {
        Ok(bytes) => {
            let response = next
                .run(axum::extract::Request::from_parts(
                    parts,
                    axum::body::Body::from(bytes),
                ))
                .await;
            // Axum's Path<String> rejects invalid UTF-8 before entering a handler. Keep
            // these route-edge failures in the same safe problem dialect as JSON/headers.
            if response.status() == StatusCode::BAD_REQUEST
                && !response
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|h| h.to_str().ok())
                    .is_some_and(|h| h.starts_with("application/problem+json"))
            {
                invalid("/params").into_response()
            } else {
                response
            }
        }
        Err(_) => too_large().into_response(),
    }
}
pub(crate) fn invalid(path: &str) -> ApiProblem {
    ApiProblem::invalid(wording::INVALID)
        .with_extra("kind", json!("invalid"))
        .with_errors(vec![crate::playout::FieldError {
            path: path.into(),
            message: wording::INVALID.into(),
        }])
}
pub(crate) fn too_large() -> ApiProblem {
    ApiProblem::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        super::problem::wording::BODY_TOO_LARGE,
    )
    .with_extra("kind", json!("tooLarge"))
}
pub(crate) fn missing() -> ApiProblem {
    ApiProblem::not_found(wording::MISSING).with_extra("kind", json!("notFound"))
}
pub(crate) fn unavailable() -> ApiProblem {
    ApiProblem::unavailable(wording::UNAVAILABLE).with_extra("kind", json!("unavailable"))
}
pub(crate) fn conflict(current: u64) -> ApiProblem {
    ApiProblem::conflict(wording::CONFLICT)
        .with_extra("kind", json!("conflict"))
        .with_extra("currentRevision", json!(current))
}
pub(crate) fn editor_error(e: EditorError) -> ApiProblem {
    match e {
        EditorError::NotFound => missing(),
        EditorError::Invalid => invalid(""),
        EditorError::Conflict { current_revision } => conflict(current_revision),
        EditorError::Durability { current_revision } => {
            ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::DURABILITY)
                .with_extra("kind", json!("durability"))
                .with_extra("committed", json!(true))
                .with_extra("currentRevision", json!(current_revision))
        }
        EditorError::Storage => {
            ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::STORAGE)
                .with_extra("kind", json!("storage"))
        }
        _ => unavailable(),
    }
}
pub(crate) fn storage(e: impl std::fmt::Display) -> ApiProblem {
    // Do not reflect package input or local paths in problem titles or log fields.
    tracing::warn!(operation = "editor library storage", error_type = %std::any::type_name_of_val(&e), "editor library operation failed");
    ApiProblem::new(StatusCode::INTERNAL_SERVER_ERROR, wording::STORAGE)
        .with_extra("kind", json!("storage"))
}
pub(crate) fn revision(headers: &HeaderMap) -> Result<u64, ApiProblem> {
    let mut all = headers.get_all(header::IF_MATCH).iter();
    let value = all
        .next()
        .ok_or_else(|| ApiProblem::new(StatusCode::PRECONDITION_REQUIRED, wording::PRECONDITION))?;
    if all.next().is_some() {
        return Err(invalid("/headers/If-Match"));
    }
    let value = value.to_str().map_err(|_| invalid("/headers/If-Match"))?;
    let decimal = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| invalid("/headers/If-Match"))?;
    if decimal.is_empty() || !decimal.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("/headers/If-Match"));
    }
    decimal.parse().map_err(|_| invalid("/headers/If-Match"))
}
pub(crate) async fn parse<T: DeserializeOwned + Send + 'static>(
    bytes: Bytes,
) -> Result<T, ApiProblem> {
    tokio::task::spawn_blocking(move || serde_json::from_slice(&bytes).map_err(|_| invalid("")))
        .await
        .map_err(|_| unavailable())?
}
pub(crate) fn library(state: &ApiState) -> Result<Library, ApiProblem> {
    state.library.clone().ok_or_else(unavailable)
}
pub(crate) async fn entry(lib: &Library, id: &str) -> Result<GraphicEntry, ApiProblem> {
    let id = Uuid::parse_str(id).map_err(|_| missing())?;
    let lib = lib.clone();
    tokio::task::spawn_blocking(move || lib.graphic(id))
        .await
        .map_err(storage)?
        .map_err(storage)?
        .ok_or_else(missing)
}
pub(crate) fn valid_name(name: &str) -> Result<(), ApiProblem> {
    if name.trim().is_empty() || name.chars().count() > 256 || name.chars().any(char::is_control) {
        return Err(invalid("/name"));
    }
    Ok(())
}
pub(crate) fn designed(lib: &Library, v: &PackageVersion) -> Option<(Document, u64)> {
    let marker = &v.manifest[package::DESIGNED_MARKER];
    if marker["formatVersion"] != 1 || marker["documentFile"] != package::DOCUMENT_FILE {
        return None;
    }
    let bytes = lib
        .read_asset(&v.content_hash, package::DOCUMENT_FILE)
        .ok()?;
    if crate::editor::fonts::sha256(&bytes) != marker["documentHash"] {
        return None;
    }
    let doc = crate::designed::parse_document(&bytes).ok()?;
    let rev = marker["documentRevision"].as_u64().filter(|r| *r > 0)?;
    (v.manifest["id"] == doc.id && marker["documentId"] == doc.id).then_some((doc, rev))
}
pub(crate) fn entry_revision(_v: &PackageVersion, g: &GraphicEntry) -> u64 {
    // The index is authoritative. Imported vendor metadata must never reset a local revision.
    g.versions.len() as u64
}
pub(crate) async fn row(state: &ApiState, g: GraphicEntry) -> Result<LibraryRow, ApiProblem> {
    let authoring_revision = if let Some(editor) = &state.editor {
        match editor.get(g.manifest_id.clone()).await {
            Ok(resource) => Some(resource.revision),
            Err(EditorError::NotFound) => None,
            Err(e) => return Err(editor_error(e)),
        }
    } else {
        None
    };
    let count = if let Some(playout) = state.playout.get() {
        playout
            .document()
            .await
            .map_err(ApiProblem::from)?
            .items
            .iter()
            .filter(|i| i.graphic.id == g.id)
            .count() as u32
    } else {
        0
    };
    let lib = library(state)?;
    tokio::task::spawn_blocking(move || {
        let v = lib.version(&g.current).map_err(storage)?;
        let thumbnail_url = g
            .thumbnails
            .first()
            .and_then(|t| t["file"].as_str())
            .map(|file| {
                let prefix = v
                    .manifest_url()
                    .rsplit_once('/')
                    .map(|(p, _)| p.to_owned())
                    .unwrap_or_default();
                format!("{prefix}/{file}")
            });
        let mut warnings = Vec::new();
        if let Some((doc, revision)) = designed(&lib, &v) {
            return Ok(LibraryRow::Designed {
                id: g.id.to_string(),
                name: g.name,
                revision: authoring_revision.unwrap_or(revision),
                warnings,
                thumbnail_url,
                used_in_rundown_items: count,
                document_id: doc.id,
            });
        }
        if v.manifest.get(package::DESIGNED_MARKER).is_some() {
            warnings.push(Issue {
                reason_code: "designedSidecarInvalid".into(),
                reason: wording::INVALID.into(),
                r#where: package::DOCUMENT_FILE.into(),
                technical: None,
                schema_path: None,
            });
        }
        Ok(LibraryRow::Coded {
            id: g.id.to_string(),
            name: g.name.clone(),
            revision: entry_revision(&v, &g),
            warnings,
            thumbnail_url,
            used_in_rundown_items: count,
        })
    })
    .await
    .map_err(storage)?
}
pub(crate) async fn rows(state: &ApiState) -> Result<Vec<LibraryRow>, ApiProblem> {
    let lib = library(state)?;
    let entries = tokio::task::spawn_blocking(move || lib.graphics())
        .await
        .map_err(storage)?
        .map_err(storage)?;
    let mut result = Vec::new();
    for entry in entries {
        result.push(row(state, entry).await?);
    }
    Ok(result)
}
fn row_revision(row: &LibraryRow) -> u64 {
    match row {
        LibraryRow::Designed { revision, .. } | LibraryRow::Coded { revision, .. } => *revision,
    }
}
async fn checked(
    state: &ApiState,
    lib: &Library,
    id: &str,
    base: u64,
) -> Result<(GraphicEntry, LibraryRow), ApiProblem> {
    let g = entry(lib, id).await?;
    let r = row(state, g.clone()).await?;
    if row_revision(&r) != base {
        return Err(conflict(row_revision(&r)));
    }
    Ok((g, r))
}
async fn rename_resource(
    state: &ApiState,
    id: String,
    base: u64,
    name: String,
) -> Result<crate::designed::api::DocumentResource, ApiProblem> {
    valid_name(&name)?;
    let editor = state.editor.as_ref().ok_or_else(unavailable)?;
    let current = editor.get(id.clone()).await.map_err(editor_error)?;
    if current.revision != base {
        return Err(conflict(current.revision));
    }
    if base == 0 {
        return editor
            .rename_private(id, base, name)
            .await
            .map_err(editor_error);
    }
    let mut doc = current.document;
    doc.name = name;
    let saved = state
        .saver
        .as_ref()
        .ok_or_else(unavailable)?
        .save(id, base, doc)
        .await
        .map_err(save_error)?;
    Ok(saved.resource)
}
pub(crate) fn save_error(e: crate::editor::save::SaveError) -> ApiProblem {
    match e {
        crate::editor::save::SaveError::Editor(e) => editor_error(e),
        crate::editor::save::SaveError::Rejected { checklist, issues } => {
            ApiProblem::invalid(wording::REJECTED)
                .with_extra("kind", json!("rejected"))
                .with_extra("checklist", json!(checklist))
                .with_extra("issues", json!(issues))
        }
        crate::editor::save::SaveError::Publish(e) => storage(e),
    }
}
#[utoipa::path(get, path="/api/v1/editor/library", tag="editor", responses((status=200, description="LibraryRow[]", body=Vec<Object>), (status=503, body=ApiProblem)))]
async fn list(State(state): State<Arc<ApiState>>) -> Result<Json<Vec<LibraryRow>>, ApiProblem> {
    Ok(Json(rows(&state).await?))
}
#[utoipa::path(patch, path="/api/v1/editor/documents/{id}/name", tag="editor", params(("id"=String,Path),("If-Match"=String,Header)), request_body=Object, responses((status=200,description="DocumentResource and ETag",body=Object),(status=409,body=ApiProblem),(status=422,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn rename_document(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let base = revision(&headers)?;
    let request: NameRequest = parse(bytes).await?;
    let resource = rename_resource(&state, id, base, request.name).await?;
    Ok((
        [(header::ETAG, format!("\"{}\"", resource.revision))],
        Json(resource),
    )
        .into_response())
}
#[utoipa::path(get, path="/api/v1/editor/library/{id}/location", tag="editor", params(("id"=String,Path)), responses((status=200,description="LocationResource",body=Object),(status=404,body=ApiProblem)))]
async fn location(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<LocationResource>, ApiProblem> {
    let lib = library(&state)?;
    let g = entry(&lib, &id).await?;
    let resource_id = format!("library-{}", g.current);
    let key = resource_id.clone();
    let path = tokio::task::spawn_blocking(move || lib.resolve_editor_location(&key))
        .await
        .map_err(storage)?
        .map_err(storage)?;
    path.ok_or_else(missing)?;
    Ok(Json(LocationResource { resource_id }))
}
async fn coded_copy(
    state: &ApiState,
    lib: Library,
    g: GraphicEntry,
    base: u64,
    metadata: CodedMetadata,
    duplicate: bool,
) -> Result<LibraryRow, ApiProblem> {
    valid_name(&metadata.name)?;
    let data = state.data.clone();
    let worker = lib.clone();
    let version = tokio::task::spawn_blocking(move || {
        let mut v = worker.version(&g.current).map_err(storage)?;
        if designed(&worker, &v).is_some() {
            return Err(invalid(""));
        }
        let mut additions = std::collections::BTreeMap::new();
        if let Some(source) = metadata.thumbnail {
            let hash = match source {
                ThumbnailSource::Asset { hash } => hash,
                // TODO(M5-E2): resolve capture ids through E's preview capture store at integration.
                ThumbnailSource::Capture { .. } => return Err(invalid("/thumbnail")),
            };
            let root = data.ok_or_else(unavailable)?.join("editor");
            let png = crate::editor::uploads::Uploads::open(&root)
                .map_err(storage)?
                .asset(&hash)
                .map_err(storage)?
                .ok_or_else(|| invalid("/thumbnail"))?;
            let (width, height) = crate::editor::references::png_dimensions(&png)
                .map_err(|_| invalid("/thumbnail"))?;
            let file = format!("editor-thumbnails/{hash}.png");
            let parent = std::path::Path::new(&v.manifest_path)
                .parent()
                .unwrap_or_else(|| std::path::Path::new(""));
            additions.insert(parent.join(&file).to_string_lossy().replace('\\', "/"), png);
            v.manifest["thumbnails"] =
                json!([{"file":file,"resolution":{"width":width,"height":height}}]);
        }
        if !v.manifest["schema"].is_null() {
            let validator = worker
                .schema_validator(&v, &v.manifest["schema"])
                .map_err(storage)?;
            if !metadata.defaults.is_empty()
                && !validator.is_valid(&Value::Object(metadata.defaults.clone()))
            {
                return Err(invalid("/defaults"));
            }
        } else if !metadata.defaults.is_empty() {
            return Err(invalid("/defaults"));
        }
        v.manifest["name"] = json!(metadata.name);
        if !metadata.defaults.is_empty() {
            let properties = v.manifest["schema"]["properties"]
                .as_object_mut()
                .ok_or_else(|| invalid("/defaults"))?;
            for (key, value) in metadata.defaults {
                let field = properties
                    .get_mut(&key)
                    .and_then(Value::as_object_mut)
                    .ok_or_else(|| invalid("/defaults"))?;
                field.insert("default".into(), value);
            }
        }
        if duplicate {
            v.manifest["id"] = json!(Uuid::now_v7().to_string());
        }
        v.manifest["v_noplayout_editor_revision"] = json!(if duplicate {
            1
        } else {
            base.checked_add(1).ok_or_else(|| invalid(""))?
        });
        worker
            .editor_copy_with_files(&g.current, v.manifest, additions)
            .map_err(|_| invalid(""))
    })
    .await
    .map_err(storage)??;
    let id = lib
        .graphic_id_of(&version.content_hash)
        .map_err(storage)?
        .ok_or_else(missing)?;
    if !duplicate {
        let worker = lib.clone();
        let hash = version.content_hash.clone();
        tokio::task::spawn_blocking(move || worker.mark_publication(&hash))
            .await
            .map_err(storage)?
            .map_err(storage)?;
        if let Some(playout) = state.playout.get() {
            playout
                .graphic_published(id, version.content_hash)
                .await
                .map_err(ApiProblem::from)?;
        }
    }
    row(state, entry(&lib, &id.to_string()).await?).await
}
#[utoipa::path(patch, path="/api/v1/editor/library/{id}/name", tag="editor", params(("id"=String,Path),("If-Match"=String,Header)), request_body=Object, responses((status=200,description="LibraryRow",body=Object),(status=409,body=ApiProblem),(status=422,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn rename(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<LibraryRow>, ApiProblem> {
    let base = revision(&headers)?;
    let request: NameRequest = parse(bytes).await?;
    valid_name(&request.name)?;
    let lib = library(&state)?;
    let _guard = lib.editor_writes.lock().await;
    let (g, r) = checked(&state, &lib, &id, base).await?;
    if let LibraryRow::Designed { document_id, .. } = r {
        rename_resource(&state, document_id, base, request.name).await?;
        return Ok(Json(row(&state, entry(&lib, &id).await?).await?));
    }
    Ok(Json(
        coded_copy(
            &state,
            lib.clone(),
            g,
            base,
            CodedMetadata {
                name: request.name,
                defaults: Default::default(),
                thumbnail: None,
            },
            false,
        )
        .await?,
    ))
}
#[utoipa::path(put, path="/api/v1/editor/library/{id}/metadata", tag="editor", params(("id"=String,Path),("If-Match"=String,Header)), request_body=Object, responses((status=200,description="LibraryRow",body=Object),(status=409,body=ApiProblem),(status=422,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn metadata(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<LibraryRow>, ApiProblem> {
    let base = revision(&headers)?;
    let request: CodedMetadata = parse(bytes).await?;
    let lib = library(&state)?;
    let _guard = lib.editor_writes.lock().await;
    let (g, _) = checked(&state, &lib, &id, base).await?;
    Ok(Json(
        coded_copy(&state, lib.clone(), g, base, request, false).await?,
    ))
}
#[utoipa::path(post, path="/api/v1/editor/library/{id}/duplicate", tag="editor", params(("id"=String,Path),("If-Match"=String,Header)), request_body=Object, responses((status=201,description="LibraryRow",body=Object),(status=409,body=ApiProblem),(status=422,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn duplicate(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Response, ApiProblem> {
    let base = revision(&headers)?;
    let request: NameRequest = parse(bytes).await?;
    valid_name(&request.name)?;
    let lib = library(&state)?;
    let _guard = lib.editor_writes.lock().await;
    let (g, r) = checked(&state, &lib, &id, base).await?;
    let result = if let LibraryRow::Designed { document_id, .. } = r {
        let copy = state
            .editor
            .as_ref()
            .ok_or_else(unavailable)?
            .duplicate(document_id, base, request.name)
            .await
            .map_err(editor_error)?;
        LibraryRow::Designed {
            id: copy.id.clone(),
            name: copy.document.name,
            revision: 0,
            warnings: vec![],
            thumbnail_url: None,
            used_in_rundown_items: 0,
            document_id: copy.id,
        }
    } else {
        coded_copy(
            &state,
            lib.clone(),
            g,
            base,
            CodedMetadata {
                name: request.name,
                defaults: Default::default(),
                thumbnail: None,
            },
            true,
        )
        .await?
    };
    Ok((StatusCode::CREATED, Json(result)).into_response())
}
#[utoipa::path(delete, path="/api/v1/editor/library/{id}", tag="editor", params(("id"=String,Path),("If-Match"=String,Header)), responses((status=200,description="Deleted",body=Object),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn delete(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Deleted>, ApiProblem> {
    let base = revision(&headers)?;
    let lib = library(&state)?;
    let _guard = lib.editor_writes.lock().await;
    let (g, r) = checked(&state, &lib, &id, base).await?;
    let playout = state.playout.get().ok_or_else(unavailable)?;
    for v in &g.versions {
        if playout
            .graphic_in_use(&v.hash)
            .await
            .map_err(ApiProblem::from)?
        {
            return Err(
                ApiProblem::conflict(super::problem::wording::GRAPHIC_IN_USE)
                    .with_extra("kind", json!("inUse")),
            );
        }
    }
    if matches!(r, LibraryRow::Designed { .. }) {
        // TODO(M5-E2): store tombstone + library deletion need a single coordinated owner.
        return Err(unavailable());
    }
    let worker = lib.clone();
    tokio::task::spawn_blocking(move || worker.delete_graphic(g.id))
        .await
        .map_err(storage)?
        .map_err(storage)?;
    Ok(Json(Deleted { id }))
}
