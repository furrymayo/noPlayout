//! Proposed editor API declarations only. TODO(M5-E): handlers, existing EventFrame integration,
//! preconditions and app-shell resource resolution; see STATUS.md. No router/OpenAPI mutation.
//! Errors use crate::http::problem::{ApiProblem, ProblemBody}; only extensions are defined here.
use super::{Asset, Data, Document, FontRecord, Raster};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Issue {
    pub reason_code: String,
    pub reason: String,
    pub r#where: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technical: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_path: Option<String>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorProblemExtensions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<Issue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRow {
    pub id: String,
    pub name: String,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentResource {
    /// Echoes document.id: portable manifest identity, not the local library UUID.
    pub id: String,
    pub document: Document,
    /// New/duplicate is private revision 0; explicit Save publishes revision 1.
    pub revision: u64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentCreate {
    pub document: Document,
}
/// Actual HTTP header, a quoted decimal revision. No duplicate body revision on documentSave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisionHeaders {
    #[serde(rename = "If-Match")]
    pub if_match: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameRequest {
    pub name: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deleted {
    pub id: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum LibraryRow {
    Designed {
        id: String,
        name: String,
        revision: u64,
        warnings: Vec<Issue>,
        #[serde(
            rename = "thumbnailUrl",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        thumbnail_url: Option<String>,
        #[serde(rename = "usedInRundownItems")]
        used_in_rundown_items: u32,
        #[serde(rename = "documentId")]
        document_id: String,
    },
    Coded {
        id: String,
        name: String,
        revision: u64,
        warnings: Vec<Issue>,
        #[serde(
            rename = "thumbnailUrl",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        thumbnail_url: Option<String>,
        #[serde(rename = "usedInRundownItems")]
        used_in_rundown_items: u32,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ThumbnailSource {
    Asset {
        hash: String,
    },
    Capture {
        #[serde(rename = "captureId")]
        capture_id: String,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodedMetadata {
    pub name: String,
    pub defaults: serde_json::Map<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<ThumbnailSource>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableFile {
    /// Archive-relative portable path, never an HTTP-supplied host path.
    pub path: String,
    pub bytes_base64: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FolderImport {
    Folder { files: Vec<PortableFile> },
}
/// Multipart transport, NOT JSON; one binary part named `file`. No filesystem path.
#[derive(Debug, Clone, PartialEq)]
pub struct MultipartFile {
    pub file: Vec<u8>,
}
/// Multipart, NOT JSON: file plus one explicit true/false redistributionConfirmed text part.
#[derive(Debug, Clone, PartialEq)]
pub struct FontUpload {
    pub file: Vec<u8>,
    pub redistribution_confirmed: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportResult {
    pub rows: Vec<LibraryRow>,
    pub issues: Vec<Issue>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChecklistStatus {
    Pending,
    Pass,
    Warning,
    Fail,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportChecklist {
    pub manifest_valid: ChecklistStatus,
    pub no_external_dependencies: ChecklistStatus,
    pub thumbnail_rendered: ChecklistStatus,
    pub font_embedding: ChecklistStatus,
}
/// Saved authoritative revision only (>=1), never an unsaved draft export. E enforces this.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportPrepare {
    pub document_revision: u64,
    pub request_id: String,
    pub allow_font_fallback: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZipMediaType {
    #[serde(rename = "application/zip")]
    Zip,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchiveArtifact {
    pub artifact_id: String,
    pub hash: String,
    pub byte_length: u64,
    pub media_type: ZipMediaType,
    pub download_url: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportPreparation {
    pub job_id: String,
    pub document_id: String,
    pub document_revision: u64,
    pub request_id: String,
    pub checklist: ExportChecklist,
    pub issues: Vec<Issue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ArchiveArtifact>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodedExportPrepare {
    pub graphic_revision: u64,
    pub request_id: String,
    pub allow_font_fallback: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodedExportPreparation {
    pub job_id: String,
    pub graphic_id: String,
    pub graphic_revision: u64,
    pub request_id: String,
    pub checklist: ExportChecklist,
    pub issues: Vec<Issue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<ArchiveArtifact>,
}
/// A local shell intent, not an engine destination-path request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExportState {
    Designed(ExportPreparation),
    Coded(CodedExportPreparation),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderExportIntent {
    pub artifact_id: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocationResource {
    pub resource_id: String,
}
/// M5-E resolves this id locally before invoking existing reveal_path(path). This is not
/// a claim that reveal_path already accepts resourceId. No incoming arbitrary host paths.
pub type RevealIntent = LocationResource;
pub const REVEAL_SHELL_COMMAND: &str = "reveal_path";
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadedAsset {
    pub hash: String,
    pub asset: Asset,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewIdentity {
    pub lease_id: String,
    /// Saved base revision, including 0 for a private new/duplicate draft.
    pub document_revision: u64,
    pub request_id: String,
    /// Monotonic per lease; many drafts can share a saved base revision.
    pub edit_sequence: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewSourceKind {
    Designed,
    Coded,
}
/// For Coded, documentRevision is the saved metadata revision. Immutable graphicVersion pins
/// unchanged code; E computes draftHash from that version plus canonical metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "sourceKind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PreviewStart {
    Designed {
        document_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        raster: Raster,
    },
    Coded {
        graphic_id: String,
        graphic_version: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        raster: Raster,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "segment", rename_all = "camelCase", deny_unknown_fields)]
pub enum CodedPlayTarget {
    In {},
    Step { step: std::num::NonZeroU32 },
    Out {},
}
/// E validates the whole Load draft and computes its canonical draftHash, storing it privately.
/// Load never publishes. Mutations require that returned hash as well as editSequence.
/// Renew/Stop work before a successful Load, so only their hash is optional.
/// E must reject Designed seek/play/pause/loop/setData/targeted capture on a Coded lease.
/// Coded uses only loadCoded/playCoded/captureCurrent plus shared lease lifecycle controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PreviewCommand {
    /// Coded-only: E hashes immutable graphicVersion plus canonical metadata, never changes code.
    LoadCoded {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        graphic_id: String,
        graphic_version: String,
        metadata: Box<CodedMetadata>,
    },
    PlayCoded {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        target: CodedPlayTarget,
    },
    /// Fresh current PNG after a paint; no arbitrary coded seek is implied.
    CaptureCurrent {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        format: PngFormat,
    },
    Load {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        document: Box<Document>,
    },
    Seek {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        segment_id: String,
        time_ms: f64,
    },
    Play {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        segment_id: String,
    },
    Pause {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
    },
    Loop {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        enabled: bool,
    },
    SetData {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        data: Data,
    },
    /// Designed preview eye filtering only; clean captures/publication never inherit it.
    SetPresentation {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        hidden_element_ids: Vec<String>,
    },
    Capture {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        format: PngFormat,
        segment_id: String,
        time_ms: f64,
        /// Ignores private eye filtering; reference/handles are never runtime pixels.
        clean: bool,
    },
    Renew {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft_hash: Option<String>,
    },
    Stop {
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft_hash: Option<String>,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PngFormat {
    #[serde(rename = "png")]
    Png,
}
/// Running always identifies validated draft bytes. Before any successful Load, lifecycle
/// states have no draft hash; afterwards they retain the last known draft identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PreviewStatus {
    Starting {
        source_kind: PreviewSourceKind,
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft_hash: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        health: Option<EditorHealth>,
    },
    Failed {
        source_kind: PreviewSourceKind,
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft_hash: Option<String>,
        issues: Vec<Issue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        health: Option<EditorHealth>,
    },
    Running {
        source_kind: PreviewSourceKind,
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        draft_hash: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        segment_id: Option<String>,
        time_ms: f64,
        paused: bool,
        r#loop: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        health: Option<EditorHealth>,
    },
    Stopped {
        source_kind: PreviewSourceKind,
        lease_id: String,
        document_revision: u64,
        request_id: String,
        edit_sequence: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        draft_hash: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        health: Option<EditorHealth>,
    },
}
/// Safe editor-only diagnostic text, never raw OS/page errors, paths or program recovery state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorFailure {
    pub reason_code: String,
    pub reason: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorHealth {
    pub rss_bytes: u64,
    pub cap_fps: u32,
    pub cef_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
    pub priority: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<EditorFailure>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JpegMediaType {
    #[serde(rename = "image/jpeg")]
    Jpeg,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PngMediaType {
    #[serde(rename = "image/png")]
    Png,
}
/// ADR0145: exact WebSocket TEXT credit, sent initially and only after the prior frame
/// has been presented or dropped. Lifecycle/no_signal stays on existing events.
pub const EDITOR_FRAME_CREDIT: &str = "next";
/// Maximum decoded inline JPEG bytes; E/U1 validate before decoding.
pub const MAX_EDITOR_JPEG_BYTES: usize = 4 * 1024 * 1024;
/// Maximum UTF-8 bytes for the whole JSON WebSocket TEXT message, including metadata.
pub const MAX_EDITOR_FRAME_TEXT_BYTES: usize = 6 * 1024 * 1024;

/// ADR0145: one JSON WebSocket TEXT message per picture, no separate binary header/payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MonitorFrame {
    /// Coded segmentId is loaded/in/step:N/out and timeMs is elapsed host-control time,
    /// NOT a coded internal timeline or arbitrary seek position.
    pub source_kind: PreviewSourceKind,
    pub lease_id: String,
    pub document_revision: u64,
    pub request_id: String,
    pub edit_sequence: u64,
    pub draft_hash: String,
    pub frame_seq: u64,
    pub segment_id: String,
    pub time_ms: f64,
    pub raster: Raster,
    pub media_type: JpegMediaType,
    /// Bounded inline data:image/jpeg;base64,... only; never a host/fetch URL or browser objectURL.
    /// At most one newest relay cell plus one in-flight frame per viewer, no backlog.
    /// E/U1 enforce prefix/media/length limits; this String is not a decoder.
    pub frame_url: String,
}
/// PNG bytes remain a separate binary download, never the monitor's base64 JSON wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureResult {
    #[cfg(noplayout_m5_identity)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub m5_identity_action: Option<u32>,
    /// Coded captures report a fresh observed host-control position, never a seek target.
    pub source_kind: PreviewSourceKind,
    /// SHA-256 of the lossless PNG, distinct from draftHash (document identity).
    pub hash: String,
    pub clean: bool,
    pub lease_id: String,
    pub document_revision: u64,
    pub request_id: String,
    pub edit_sequence: u64,
    pub draft_hash: String,
    pub frame_seq: u64,
    pub segment_id: String,
    pub time_ms: f64,
    pub raster: Raster,
    pub media_type: PngMediaType,
    pub capture_id: String,
    pub download_url: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryPayload {
    pub rows: Vec<LibraryRow>,
}
/// TODO(M5-E): adapt to existing http::events::EventFrame, not a second event socket;
/// see STATUS.md. Preview payload carries draft hash/editSequence as well as saved revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum EditorEvent {
    EditorDocument {
        rev: u64,
        epoch: String,
        payload: Box<DocumentResource>,
    },
    EditorLibrary {
        rev: u64,
        epoch: String,
        payload: LibraryPayload,
    },
    EditorPreview {
        rev: u64,
        epoch: String,
        payload: Box<PreviewStatus>,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteDescriptor {
    pub name: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub transport: &'static str,
    pub if_match: bool,
    pub content_type: &'static str,
    pub request: &'static str,
    pub response: &'static str,
}
macro_rules! route_transport {
    () => {
        "http"
    };
    ($transport:literal) => {
        $transport
    };
}
macro_rules! routes {
    ($(($name:literal, $method:literal, $path:literal, $if_match:literal, $content:literal, $request:literal, $response:literal $(, $transport:literal)?)),+ $(,)?) => { &[$(RouteDescriptor { name: $name, method: $method, path: $path, transport: route_transport!($($transport)?), if_match: $if_match, content_type: $content, request: $request, response: $response }),+] };
}
/// Names point to the wire types above (plus Document, FontRecord). ZIP is binary.
pub const ROUTES: &[RouteDescriptor] = routes![
    (
        "documentsList",
        "GET",
        "/api/v1/editor/documents",
        false,
        "none",
        "none",
        "DocumentRow[]"
    ),
    (
        "documentCreate",
        "POST",
        "/api/v1/editor/documents",
        false,
        "application/json",
        "DocumentCreate",
        "DocumentResource"
    ),
    (
        "documentGet",
        "GET",
        "/api/v1/editor/documents/{id}",
        false,
        "none",
        "none",
        "DocumentResource"
    ),
    (
        "documentSave",
        "PUT",
        "/api/v1/editor/documents/{id}",
        true,
        "application/json",
        "Document",
        "DocumentResource"
    ),
    (
        "documentDuplicate",
        "POST",
        "/api/v1/editor/documents/{id}/duplicate",
        true,
        "application/json",
        "NameRequest",
        "DocumentResource"
    ),
    (
        "documentRename",
        "PATCH",
        "/api/v1/editor/documents/{id}/name",
        true,
        "application/json",
        "NameRequest",
        "DocumentResource"
    ),
    (
        "documentDelete",
        "DELETE",
        "/api/v1/editor/documents/{id}",
        true,
        "none",
        "none",
        "Deleted"
    ),
    (
        "libraryList",
        "GET",
        "/api/v1/editor/library",
        false,
        "none",
        "none",
        "LibraryRow[]"
    ),
    (
        "libraryDuplicate",
        "POST",
        "/api/v1/editor/library/{id}/duplicate",
        true,
        "application/json",
        "NameRequest",
        "LibraryRow"
    ),
    (
        "libraryRename",
        "PATCH",
        "/api/v1/editor/library/{id}/name",
        true,
        "application/json",
        "NameRequest",
        "LibraryRow"
    ),
    (
        "libraryDelete",
        "DELETE",
        "/api/v1/editor/library/{id}",
        true,
        "none",
        "none",
        "Deleted"
    ),
    (
        "codedMetadataSave",
        "PUT",
        "/api/v1/editor/library/{id}/metadata",
        true,
        "application/json",
        "CodedMetadata",
        "LibraryRow"
    ),
    (
        "libraryLocation",
        "GET",
        "/api/v1/editor/library/{id}/location",
        false,
        "none",
        "none",
        "LocationResource"
    ),
    (
        "importZip",
        "POST",
        "/api/v1/editor/import/zip",
        false,
        "multipart/form-data",
        "MultipartFile",
        "ImportResult"
    ),
    (
        "importFolder",
        "POST",
        "/api/v1/editor/import/folder",
        false,
        "application/json",
        "FolderImport",
        "ImportResult"
    ),
    (
        "exportPrepare",
        "POST",
        "/api/v1/editor/documents/{id}/export",
        true,
        "application/json",
        "ExportPrepare",
        "ExportPreparation"
    ),
    (
        "exportState",
        "GET",
        "/api/v1/editor/exports/{jobId}",
        false,
        "none",
        "none",
        "ExportState"
    ),
    (
        "artifactDownload",
        "GET",
        "/api/v1/editor/artifacts/{artifactId}",
        false,
        "none",
        "none",
        "ZIP"
    ),
    (
        "previewStart",
        "POST",
        "/api/v1/editor/preview/leases",
        false,
        "application/json",
        "PreviewStart",
        "PreviewStatus"
    ),
    (
        "previewState",
        "GET",
        "/api/v1/editor/preview/leases/{leaseId}",
        false,
        "none",
        "none",
        "PreviewStatus"
    ),
    (
        "previewStop",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/stop",
        false,
        "application/json",
        "PreviewCommand:stop",
        "PreviewStatus"
    ),
    (
        "previewLoad",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/load",
        false,
        "application/json",
        "PreviewCommand:load",
        "PreviewStatus"
    ),
    (
        "previewSeek",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/seek",
        false,
        "application/json",
        "PreviewCommand:seek",
        "PreviewStatus"
    ),
    (
        "previewPlay",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/play",
        false,
        "application/json",
        "PreviewCommand:play",
        "PreviewStatus"
    ),
    (
        "previewPause",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/pause",
        false,
        "application/json",
        "PreviewCommand:pause",
        "PreviewStatus"
    ),
    (
        "previewLoop",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/loop",
        false,
        "application/json",
        "PreviewCommand:loop",
        "PreviewStatus"
    ),
    (
        "previewSetData",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/data",
        false,
        "application/json",
        "PreviewCommand:setData",
        "PreviewStatus"
    ),
    (
        "previewCapture",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/capture",
        false,
        "application/json",
        "PreviewCommand:capture",
        "CaptureResult"
    ),
    (
        "fontsList",
        "GET",
        "/api/v1/editor/fonts",
        false,
        "none",
        "none",
        "FontRecord[]"
    ),
    (
        "fontUpload",
        "POST",
        "/api/v1/editor/fonts",
        false,
        "multipart/form-data",
        "FontUpload",
        "FontRecord"
    ),
    (
        "assetUpload",
        "POST",
        "/api/v1/editor/assets",
        false,
        "multipart/form-data",
        "MultipartFile",
        "UploadedAsset"
    ),
    (
        "previewRenew",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/renew",
        false,
        "application/json",
        "PreviewCommand:renew",
        "PreviewStatus"
    ),
    (
        "previewFrames",
        "GET",
        "/api/v1/editor/preview/leases/{leaseId}/frames",
        false,
        "none",
        "none",
        "MonitorFrame",
        "websocket"
    ),
    (
        "captureDownload",
        "GET",
        "/api/v1/editor/captures/{captureId}",
        false,
        "none",
        "none",
        "PNG"
    ),
    (
        "codedExportPrepare",
        "POST",
        "/api/v1/editor/library/{id}/export",
        true,
        "application/json",
        "CodedExportPrepare",
        "CodedExportPreparation"
    ),
    (
        "previewLoadCoded",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/load-coded",
        false,
        "application/json",
        "PreviewCommand:loadCoded",
        "PreviewStatus"
    ),
    (
        "previewPlayCoded",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/play-coded",
        false,
        "application/json",
        "PreviewCommand:playCoded",
        "PreviewStatus"
    ),
    (
        "previewCaptureCurrent",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/capture-current",
        false,
        "application/json",
        "PreviewCommand:captureCurrent",
        "CaptureResult"
    ),
    (
        "referenceUpload",
        "POST",
        "/api/v1/editor/references",
        false,
        "multipart/form-data",
        "MultipartFile",
        "UploadedAsset"
    ),
    (
        "referenceDownload",
        "GET",
        "/api/v1/editor/references/{hash}",
        false,
        "none",
        "none",
        "PNG"
    ),
    (
        "previewPresentation",
        "POST",
        "/api/v1/editor/preview/leases/{leaseId}/presentation",
        false,
        "application/json",
        "PreviewCommand:setPresentation",
        "PreviewStatus"
    ),
];
// Keep the font response tied to the document's single font-record definition.
pub type FontsResponse = Vec<FontRecord>;
