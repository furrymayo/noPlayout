//! Frozen export routes. Jobs pin a saved revision and immutable version before any build.
use super::{artifacts::Store, common};
use crate::{
    designed::api::*,
    editor::{fonts, package, runtime::RuntimeArtifact},
    http::{ApiProblem, ApiState},
};
use axum::{
    Json,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use std::{collections::BTreeMap, io::Write, path::PathBuf, sync::Arc};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn router(state: Arc<ApiState>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(designed_prepare))
        .routes(routes!(coded_prepare))
        .routes(routes!(job_state))
        .routes(routes!(download))
        .layer(DefaultBodyLimit::max(crate::http::editor::BODY_LIMIT))
        .layer(axum::middleware::from_fn(common::buffer))
        .with_state(state)
}
fn data(state: &ApiState) -> Result<PathBuf, ApiProblem> {
    state.data.clone().ok_or_else(common::unavailable)
}
fn cache(data: &std::path::Path) -> Result<Store, ApiProblem> {
    Store::open(data, crate::outputs::utc_ms()).map_err(common::storage)
}
fn request_id(id: &str) -> Result<(), ApiProblem> {
    if id.is_empty() || id.chars().count() > 128 || id.chars().any(char::is_control) {
        return Err(common::invalid("/requestId"));
    }
    Ok(())
}
fn issue(code: &str, reason: &str) -> Issue {
    Issue {
        reason_code: code.into(),
        reason: reason.into(),
        r#where: "Package".into(),
        technical: None,
        schema_path: None,
    }
}
fn coded_font_issues(files: &BTreeMap<String, Vec<u8>>, data: &std::path::Path) -> Vec<Issue> {
    files
        .iter()
        .filter(|(path, _)| {
            ["ttf", "otf", "woff", "woff2", "ttc"]
                .iter()
                .any(|extension| path.to_ascii_lowercase().ends_with(&format!(".{extension}")))
        })
        .filter_map(|(path, bytes)| {
            let hash = fonts::sha256(bytes);
            let allowed = if let Some(font) = fonts::bundled_by_hash(&hash) {
                font.record.embedding.verdict == crate::designed::EmbeddingVerdict::Allowed
            } else {
                crate::editor::uploads::Uploads::open(&data.join("editor"))
                    .and_then(|uploads| uploads.font(&hash))
                    .ok()
                    .flatten()
                    .is_some_and(|font| {
                        font.record.embedding.verdict == crate::designed::EmbeddingVerdict::Allowed
                    })
            };
            if allowed {
                return None;
            }
            let reason = format!(
                "The font {path} hasn't been imported with redistribution permission, so this graphic can't be exported. Import it with Import font in the Library's Fonts list, then export again."
            );
            let mut problem = issue("fontUnknown", &reason);
            problem.r#where = path.clone();
            Some(problem)
        })
        .collect()
}
fn pending() -> ExportChecklist {
    ExportChecklist {
        manifest_valid: ChecklistStatus::Pending,
        no_external_dependencies: ChecklistStatus::Pending,
        thumbnail_rendered: ChecklistStatus::Pending,
        font_embedding: ChecklistStatus::Pending,
    }
}
fn zip_files(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, ApiProblem> {
    let total = files
        .values()
        .try_fold(0u64, |sum, b| sum.checked_add(b.len() as u64))
        .ok_or_else(common::too_large)?;
    if total > super::artifacts::MAX_ARTIFACT_BYTES {
        return Err(common::too_large());
    }
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    for (path, bytes) in files {
        zip.start_file(path, options).map_err(common::storage)?;
        zip.write_all(bytes).map_err(common::storage)?;
    }
    Ok(zip.finish().map_err(common::storage)?.into_inner())
}
#[utoipa::path(post,path="/api/v1/editor/documents/{id}/export",tag="editor",params(("id"=String,Path),("If-Match"=String,Header)),request_body(content=Object,description="ExportPrepare"),responses((status=200,description="ExportPreparation",body=Object),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn designed_prepare(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<ExportState>, ApiProblem> {
    let base = common::revision(&headers)?;
    let req: ExportPrepare = common::parse(bytes).await?;
    request_id(&req.request_id)?;
    if req.document_revision != base || base == 0 {
        return Err(common::invalid("/documentRevision"));
    }
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let _guard = gate.lock_owned().await;
    let editor = state.editor.as_ref().ok_or_else(common::unavailable)?;
    let saved = editor.get(id.clone()).await.map_err(common::editor_error)?;
    if saved.revision != base {
        return Err(common::conflict(saved.revision));
    }
    let publication = editor
        .publications()
        .await
        .map_err(common::editor_error)?
        .into_iter()
        .find(|p| p.document_id == id && p.document_revision == base)
        .ok_or_else(common::missing)?;
    let data = data(&state)?;
    let result = tokio::task::spawn_blocking(move || {
        let _guard = _guard;
        let version = lib
            .version(&publication.package_hash)
            .map_err(common::storage)?;
        let doc = saved.document;
        let thumbnail = lib
            .read_asset(&version.content_hash, package::THUMBNAIL_FILE)
            .map_err(common::storage)?;
        let asset = |hash: &str| {
            doc.assets.get(hash).and_then(|a| {
                lib.read_asset(
                    &version.content_hash,
                    &format!("assets/{hash}.{}", a.extension),
                )
                .ok()
            })
        };
        let font = |hash: &str| {
            if let Some(bundled) = fonts::bundled_by_hash(hash) {
                return Some(package::ResolvedFont::from(bundled));
            }
            let record = doc.fonts.iter().find(|f| f.hash == hash)?.clone();
            let bytes = lib
                .read_asset(
                    &version.content_hash,
                    &format!("fonts/{hash}.{}", package::extension_str(record.extension)),
                )
                .ok()?;
            let licence = lib
                .read_asset(&version.content_hash, &format!("fonts/{hash}.LICENSE.txt"))
                .ok();
            // A sidecar's own permission claim is not evidence. C1 consent is stored locally,
            // tied to this exact font hash, and rechecked for preparation (never at download).
            let attested = crate::editor::uploads::Uploads::open(&data.join("editor"))
                .and_then(|uploads| uploads.font(hash))
                .ok()
                .flatten()
                .is_some_and(|font| {
                    font.record.embedding.licence == crate::designed::LicenceVerdict::Attested
                });
            let verdict = fonts::licence_verdict(
                licence.as_ref().map(|b| fonts::sha256(b)).as_deref(),
                attested,
            );
            let mut record = record;
            record.embedding = fonts::sfnt_embedding(&bytes, verdict);
            Some(package::ResolvedFont {
                record,
                bytes,
                licence,
            })
        };
        let runtime = RuntimeArtifact::embedded();
        let built = package::build(&package::Sources {
            document: &doc,
            revision: base,
            runtime: &runtime,
            thumbnail_png: &thumbnail,
            asset: &asset,
            font: &font,
            allow_font_fallback: req.allow_font_fallback,
        });
        let (checklist, issues, zip) = match built {
            Ok(built) => {
                let exported =
                    package::publish(&built, &data.join("editor").join("export-staging"), &lib)
                        .map_err(common::storage)?;
                let zip = package::zip_version(&lib, &exported).map_err(common::storage)?;
                (built.checklist, built.issues, Some(zip))
            }
            Err(e) => (e.checklist, e.issues, None),
        };
        let prepared = ExportState::Designed(ExportPreparation {
            job_id: uuid::Uuid::now_v7().to_string(),
            document_id: id,
            document_revision: base,
            request_id: req.request_id,
            checklist,
            issues,
            artifact: None,
        });
        cache(&data)?
            .put(prepared, publication.package_hash, &doc.name, zip)
            .map_err(common::storage)
    })
    .await
    .map_err(common::storage)??;
    Ok(Json(result))
}
#[utoipa::path(post,path="/api/v1/editor/library/{id}/export",tag="editor",params(("id"=String,Path),("If-Match"=String,Header)),request_body(content=Object,description="CodedExportPrepare"),responses((status=200,description="CodedExportPreparation",body=Object),(status=404,body=ApiProblem),(status=409,body=ApiProblem),(status=422,body=ApiProblem),(status=428,body=ApiProblem)))]
async fn coded_prepare(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<ExportState>, ApiProblem> {
    let base = common::revision(&headers)?;
    let req: CodedExportPrepare = common::parse(bytes).await?;
    request_id(&req.request_id)?;
    if base != req.graphic_revision {
        return Err(common::invalid("/graphicRevision"));
    }
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let _guard = gate.lock_owned().await;
    let g = common::entry(&lib, &id).await?;
    let data = data(&state)?;
    let prepared = tokio::task::spawn_blocking(move || {
        let _guard = _guard;
        let v = lib.version(&g.current).map_err(common::storage)?;
        let revision = common::entry_revision(&v, &g);
        if base != revision {
            return Err(common::conflict(revision));
        }
        if common::designed(&lib, &v).is_some() {
            return Err(common::invalid(""));
        }
        let files = lib.editor_inventory(&g.current).map_err(common::storage)?;
        let mut checklist = pending();
        checklist.manifest_valid = ChecklistStatus::Pass;
        let mut issues = package::scan_external(&files);
        checklist.no_external_dependencies = if issues.is_empty() {
            ChecklistStatus::Pass
        } else {
            ChecklistStatus::Fail
        };
        let parent = std::path::Path::new(&v.manifest_path)
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""));
        let thumb = v.manifest["thumbnails"]
            .as_array()
            .and_then(|ts| ts.first())
            .and_then(|t| t["file"].as_str())
            .and_then(|p| files.get(&parent.join(p).to_string_lossy().replace('\\', "/")));
        checklist.thumbnail_rendered = if thumb
            .and_then(|b| package::png_dimensions(b))
            .is_some_and(|(w, h)| w > 0 && h > 0 && w <= 8192 && h <= 8192)
        {
            ChecklistStatus::Pass
        } else {
            issues.push(issue(
                "thumbnailInvalid",
                package::wording::THUMBNAIL_INVALID,
            ));
            ChecklistStatus::Fail
        };
        let font_issues = coded_font_issues(&files, &data);
        checklist.font_embedding = if font_issues.is_empty() {
            ChecklistStatus::Pass
        } else {
            issues.extend(font_issues);
            ChecklistStatus::Fail
        };
        // Coded font fallback cannot rewrite arbitrary code/CSS safely: unknown files fail closed.
        let zip = if issues.is_empty() {
            Some(zip_files(&files)?)
        } else {
            None
        };
        let prepared = ExportState::Coded(CodedExportPreparation {
            job_id: uuid::Uuid::now_v7().to_string(),
            graphic_id: id,
            graphic_revision: base,
            request_id: req.request_id,
            checklist,
            issues,
            artifact: None,
        });
        cache(&data)?
            .put(prepared, g.current, &g.name, zip)
            .map_err(common::storage)
    })
    .await
    .map_err(common::storage)??;
    Ok(Json(prepared))
}
#[utoipa::path(get,path="/api/v1/editor/exports/{jobId}",tag="editor",params(("jobId"=String,Path)),responses((status=200,description="ExportState",body=Object),(status=404,body=ApiProblem)))]
async fn job_state(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<ExportState>, ApiProblem> {
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let _guard = gate.lock_owned().await;
    let data = data(&state)?;
    let found = tokio::task::spawn_blocking(move || {
        let _guard = _guard;
        cache(&data)?.state(&id).map_err(common::storage)
    })
    .await
    .map_err(common::storage)??;
    Ok(Json(found.ok_or_else(common::missing)?))
}
#[utoipa::path(get,path="/api/v1/editor/artifacts/{artifactId}",tag="editor",params(("artifactId"=String,Path)),responses((status=200,description="Immutable prepared ZIP",content_type="application/zip",body=Vec<u8>),(status=404,body=ApiProblem)))]
async fn download(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Response, ApiProblem> {
    let lib = common::library(&state)?;
    let gate = lib.editor_writes.clone();
    let _guard = gate.lock_owned().await;
    let data = data(&state)?;
    let key = id.clone();
    let found = tokio::task::spawn_blocking(move || {
        let _guard = _guard;
        cache(&data)?.open_download(&key).map_err(common::storage)
    })
    .await
    .map_err(common::storage)??;
    let download = found.ok_or_else(common::missing)?;
    let filename = download.filename.clone();
    let length = download.byte_length;
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, length.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
            (header::ETAG, format!("\"{id}\"")),
            (header::CACHE_CONTROL, "private, no-store".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        axum::body::Body::from_stream(download.into_stream()),
    )
        .into_response())
}

#[cfg(test)]
mod uf_tests {
    use super::*;
    #[test]
    fn uf_n4_each_unknown_font_names_its_file_but_known_hashes_pass() {
        let data = crate::editor::testing::temp_dir("uf-font-issues");
        let files = BTreeMap::from([
            ("fonts/First.ttf".into(), b"unknown one".to_vec()),
            ("fonts/Second.OTF".into(), b"unknown two".to_vec()),
            (
                "fonts/Known.woff2".into(),
                fonts::bundled()[0].bytes.to_vec(),
            ),
            ("graphic.mjs".into(), b"// code, not a font".to_vec()),
        ]);
        let issues = coded_font_issues(&files, &data);
        assert_eq!(issues.len(), 2);
        for (issue, file) in issues.iter().zip(["fonts/First.ttf", "fonts/Second.OTF"]) {
            assert_eq!(issue.reason_code, "fontUnknown");
            assert_eq!(issue.r#where, file);
            assert_eq!(
                issue.reason,
                format!(
                    "The font {file} hasn't been imported with redistribution permission, so this graphic can't be exported. Import it with Import font in the Library's Fonts list, then export again."
                )
            );
        }
        std::fs::remove_dir_all(data).unwrap();
    }
}
