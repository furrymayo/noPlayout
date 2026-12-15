//! Editor-only preview transport. The public frame must match the JPEG's exact paint sequence.
use crate::{
    designed::api::{self, MonitorFrame},
    editor::preview::{FrameIdentity, Frames},
};
use axum::{
    extract::{
        Path, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    response::{IntoResponse, Response},
};
use std::{sync::Arc, time::Duration};

pub(super) fn load_permit() -> Result<tokio::sync::SemaphorePermit<'static>, crate::http::ApiProblem>
{
    static BUILD: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    BUILD
        .try_acquire()
        .map_err(|_| super::problem(crate::editor::EditorError::Busy))
}

#[utoipa::path(post, path = "/api/v1/editor/preview/leases/{leaseId}/load", tag = "editor", params(("leaseId" = String, Path)), request_body(content = Object, description = "PreviewCommand:load"), responses((status = 200, description = "PreviewStatus", body = Object), (status = 404, body = crate::http::ApiProblem), (status = 409, body = crate::http::ApiProblem), (status = 422, body = crate::http::ApiProblem), (status = 503, body = crate::http::ApiProblem)))]
pub(super) async fn load(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(lease): Path<String>,
    bytes: axum::body::Bytes,
) -> Result<Response, crate::http::ApiProblem> {
    let preview = super::preview(&state)?;
    let permit = load_permit()?;
    let command: api::PreviewCommand = super::parse(bytes).await?;
    super::lease_of(&command, &lease)?;
    let api::PreviewCommand::Load {
        lease_id,
        document_revision,
        request_id,
        edit_sequence,
        document,
    } = command
    else {
        return Err(super::problem(crate::editor::EditorError::Invalid));
    };
    // Validate the saved base independently of the lease; building a transient draft never
    // publishes it or changes the private/published document revision.
    let editor = state
        .editor
        .as_ref()
        .ok_or_else(|| super::problem(crate::editor::EditorError::Unavailable))?;
    let saved = editor
        .get(document.id.clone())
        .await
        .map_err(super::problem)?;
    if saved.revision != document_revision {
        return Err(super::problem(crate::editor::EditorError::Conflict {
            current_revision: saved.revision,
        }));
    }
    let root = state
        .data
        .clone()
        .ok_or_else(|| super::problem(crate::editor::EditorError::Unavailable))?;
    let library = state.library.clone();
    let draft = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        build_draft(&document, document_revision, &root, library.as_ref())
    })
    .await
    .map_err(|_| super::problem(crate::editor::EditorError::Unavailable))??;
    let status = preview
        .load_draft(
            api::PreviewIdentity {
                lease_id,
                document_revision,
                request_id,
                edit_sequence,
            },
            draft,
        )
        .await
        .map_err(super::preview_problem)?;
    Ok(super::identity_status(status, &preview))
}

fn build_draft(
    document: &crate::designed::Document,
    revision: u64,
    root: &std::path::Path,
    library: Option<&crate::library::Library>,
) -> Result<crate::editor::drafts::Inventory, crate::http::ApiProblem> {
    use crate::editor::{
        drafts::{DraftError, Inventory},
        fonts, package,
        runtime::RuntimeArtifact,
        uploads::Uploads,
    };
    let invalid = || super::problem(crate::editor::EditorError::Invalid);
    let uploads = Uploads::open(&root.join("editor")).map_err(|error| {
        tracing::warn!(operation = "preview load", %error, "editor upload store unavailable");
        super::problem(crate::editor::EditorError::Storage)
    })?;
    // Old immutable versions remain legitimate sources of hash-addressed bytes after edits.
    // Only this document's manifest identity is searched, never caller-supplied paths.
    let versions: Vec<String> = match library {
        Some(lib) => lib.graphics().map_err(|error| {
            tracing::warn!(operation = "preview load", %error, "editor library inventory unavailable");
            super::problem(crate::editor::EditorError::Storage)
        })?.into_iter().filter(|g| g.manifest_id == document.id)
            .flat_map(|g| g.versions.into_iter().rev().map(|v| v.hash)).collect(),
        None => Vec::new(),
    };
    let read = |path: &str| {
        versions
            .iter()
            .find_map(|v| library?.read_asset(v, path).ok())
    };
    let asset = |hash: &str| {
        uploads.asset(hash).ok().flatten().or_else(|| {
            let record = document.assets.get(hash)?;
            read(&format!("assets/{hash}.{}", record.extension))
        })
    };
    let font = |hash: &str| {
        uploads.font(hash).ok().flatten().or_else(|| {
            let mut record = document.fonts.iter().find(|f| f.hash == hash)?.clone();
            let bytes = read(&format!(
                "fonts/{hash}.{}",
                package::extension_str(record.extension)
            ))?;
            let licence = read(&format!("fonts/{hash}.LICENSE.txt"));
            // Sidecar consent is not trusted. Uploads above carries local C1 attestation; an
            // immutable package here can supply only a reviewed licence hash, like E2 export.
            let verdict = fonts::licence_verdict(
                licence.as_ref().map(|b| fonts::sha256(b)).as_deref(),
                false,
            );
            record.embedding = fonts::sfnt_embedding(&bytes, verdict);
            Some(package::ResolvedFont {
                record,
                bytes,
                licence,
            })
        })
    };
    Inventory::build(&package::Sources {
        document,
        revision,
        runtime: &RuntimeArtifact::embedded(),
        thumbnail_png: &[],
        asset: &asset,
        font: &font,
        allow_font_fallback: false,
    })
    .map_err(|error| {
        tracing::info!(operation = "preview load", "transient draft refused");
        match error {
            DraftError::Build(error) => {
                invalid().with_extra("issues", serde_json::json!(error.issues))
            }
            DraftError::Media => invalid(),
        }
    })
}

// The existing access gate wraps this route. No second listener or token/origin policy.
#[utoipa::path(get, path = "/api/v1/editor/preview/leases/{leaseId}/frames", tag = "editor", params(("leaseId" = String, Path)), responses((status = 101, description = "Credit-driven MonitorFrame JSON TEXT; send next"), (status = 404, body = crate::http::ApiProblem), (status = 503, body = crate::http::ApiProblem)))]
pub(super) async fn frames(
    State(state): State<Arc<crate::http::ApiState>>,
    Path(lease): Path<String>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Result<Response, crate::http::ApiProblem> {
    let preview = super::preview(&state)?;
    preview
        .state(lease.clone())
        .await
        .map_err(super::preview_problem)?;
    let ws = ws.map_err(|_| super::problem(crate::editor::EditorError::Invalid))?;
    let frames = preview
        .frames(&lease)
        .ok_or_else(|| super::preview_problem(crate::editor::preview::PreviewError::Unavailable))?;
    Ok(ws
        .max_message_size(128)
        .on_upgrade(move |socket| serve(socket, lease, frames))
        .into_response())
}

async fn serve(mut socket: WebSocket, lease: String, mut frames: Frames) {
    let mut credit = false;
    let mut sent = 0;
    loop {
        let identity = frames.identity.borrow_and_update().clone();
        let latest = frames.latest.borrow_and_update().clone();
        if credit
            && let (Some(identity), Some(latest)) = (identity, latest)
            && identity.frame_seq > sent
            && identity.frame_seq == latest.frame.k
        {
            // Bounded encoding off the async executor, never in the supervisor or air path.
            let next = identity.frame_seq;
            let id = lease.clone();
            let text =
                tokio::task::spawn_blocking(move || frame_text(&id, &identity, &latest.frame))
                    .await;
            if let Ok(Some(text)) = text {
                // A reload/Stop may have revoked identity while encoding. Never send it then.
                if frames
                    .identity
                    .borrow()
                    .as_ref()
                    .is_some_and(|i| i.frame_seq == next && i.lease_id == lease)
                {
                    if !matches!(
                        tokio::time::timeout(
                            Duration::from_secs(2),
                            socket.send(Message::Text(text.into()))
                        )
                        .await,
                        Ok(Ok(()))
                    ) {
                        break;
                    }
                    credit = false;
                    sent = next;
                }
            }
        }
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) if text.as_str() == api::EDITOR_FRAME_CREDIT && !credit => credit = true,
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {},
                _ => break,
            },
            result = frames.latest.changed() => if result.is_err() { break; },
            result = frames.identity.changed() => if result.is_err() { break; },
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), socket.send(Message::Close(None))).await;
}

fn frame_text(
    lease: &str,
    identity: &FrameIdentity,
    frame: &noplayout_proto::MonitorFrame,
) -> Option<String> {
    if identity.lease_id != lease
        || identity.frame_seq != frame.k
        || frame.width != crate::editor::preview::RELAY_MONITOR.width
        || frame.height != crate::editor::preview::RELAY_MONITOR.height
        || frame.jpeg.len() > api::MAX_EDITOR_JPEG_BYTES
        || !frame.jpeg.starts_with(&[255, 216])
        || !frame.jpeg.ends_with(&[255, 217])
    {
        return None;
    }
    let wire = MonitorFrame {
        source_kind: identity.source_kind,
        lease_id: identity.lease_id.clone(),
        document_revision: identity.document_revision,
        request_id: identity.request_id.clone(),
        edit_sequence: identity.edit_sequence,
        draft_hash: identity.draft_hash.clone(),
        frame_seq: frame.k,
        segment_id: identity.segment_id.clone(),
        time_ms: identity.time_ms,
        raster: identity.raster.clone(),
        media_type: api::JpegMediaType::Jpeg,
        frame_url: format!("data:image/jpeg;base64,{}", base64(&frame.jpeg)),
    };
    let text = serde_json::to_string(&wire).ok()?;
    (text.len() <= api::MAX_EDITOR_FRAME_TEXT_BYTES).then_some(text)
}

// RFC4648 standard alphabet and padding; no dependency added for the inline-only transport.
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[usize::from(a >> 2)] as char);
        out.push(TABLE[usize::from((a & 3) << 4 | b >> 4)] as char);
        out.push(if chunk.len() > 1 {
            TABLE[usize::from((b & 15) << 2 | c >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[usize::from(c & 63)] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designed::api::PreviewSourceKind;
    #[test]
    fn only_one_transient_builder_can_run_at_once() {
        let first = load_permit().unwrap();
        assert!(load_permit().is_err());
        drop(first);
        assert!(load_permit().is_ok());
    }
    #[test]
    fn base64_alphabet_and_padding_are_standard() {
        for (bytes, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), expected);
        }
    }
    #[test]
    fn transient_sources_resolve_uploads_and_immutable_versions_without_publishing() {
        use crate::editor::{package, runtime::RuntimeArtifact, testing, uploads::Uploads};
        let root = testing::temp_dir("preview-source");
        let doc = testing::example_document();
        let library = crate::library::Library::open(root.join("library")).unwrap();
        assert!(
            build_draft(&doc, 0, &root, Some(&library)).is_err(),
            "missing image must be refused"
        );
        let uploads = Uploads::open(&root.join("editor")).unwrap();
        uploads.put_image(&testing::example_asset()).unwrap();
        let from_upload = build_draft(&doc, 0, &root, Some(&library)).unwrap();
        assert_eq!(from_upload.document().id, doc.id);
        assert!(
            library.graphics().unwrap().is_empty(),
            "preview never publishes"
        );
        let runtime = RuntimeArtifact::embedded();
        let built = package::build(&package::Sources {
            document: &doc,
            revision: 1,
            runtime: &runtime,
            thumbnail_png: &testing::solid_png(doc.raster.width, doc.raster.height, [0, 0, 0]),
            asset: &|hash| uploads.asset(hash).ok().flatten(),
            font: &|hash| uploads.font(hash).ok().flatten(),
            allow_font_fallback: false,
        })
        .unwrap();
        package::publish(&built, &root.join("staging"), &library).unwrap();
        let before = library.graphics().unwrap();
        drop(uploads);
        std::fs::remove_dir_all(root.join("editor/uploads")).unwrap();
        let from_library = build_draft(&doc, 0, &root, Some(&library)).unwrap();
        assert_eq!(from_library.hash(), from_upload.hash());
        assert_eq!(library.graphics().unwrap(), before);
        std::fs::remove_dir_all(root).unwrap();
    }
    fn identity() -> FrameIdentity {
        FrameIdentity {
            frame_seq: 7,
            source_kind: PreviewSourceKind::Designed,
            lease_id: "lease".into(),
            document_revision: 3,
            request_id: "load".into(),
            edit_sequence: 5,
            draft_hash: "a".repeat(64),
            raster: crate::editor::testing::example_document().raster,
            segment_id: "in".into(),
            time_ms: 125.0,
        }
    }
    fn jpeg() -> noplayout_proto::MonitorFrame {
        noplayout_proto::MonitorFrame {
            k: 7,
            width: 960,
            height: 540,
            jpeg: vec![255, 216, 255, 217],
        }
    }
    #[test]
    fn wire_frame_uses_the_exact_jpeg_identity_not_the_latest_observation() {
        let id = identity();
        let frame = jpeg();
        let text = frame_text("lease", &id, &frame).expect("matching paint");
        let wire: MonitorFrame = serde_json::from_str(&text).unwrap();
        assert_eq!(wire.frame_seq, frame.k);
        assert_eq!(wire.raster, id.raster);
        assert_eq!(wire.time_ms, 125.0);
        assert_eq!(wire.edit_sequence, 5);
        assert_eq!(wire.request_id, "load");
        assert_eq!(wire.draft_hash, id.draft_hash);
        assert_eq!(wire.frame_url, "data:image/jpeg;base64,/9j/2Q==");
        assert!(frame_text("other", &id, &frame).is_none());
        for seq in [6, 8] {
            let mut other = id.clone();
            other.frame_seq = seq;
            assert!(frame_text("lease", &other, &frame).is_none());
        }
        let mut other = frame.clone();
        other.width = 1920;
        assert!(frame_text("lease", &id, &other).is_none());
        let mut other = frame.clone();
        other.jpeg = vec![0; crate::designed::api::MAX_EDITOR_JPEG_BYTES + 1];
        assert!(frame_text("lease", &id, &other).is_none());
    }
}
