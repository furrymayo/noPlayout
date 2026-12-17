// Declarations only. TODO(M5-E): register handlers/events and connect the existing app shell;
// see STATUS.md. These are NOT added to the live route table/OpenAPI in A0.
import type { ApiProblem } from '../ui/lib/types';
import type { Asset, ContentHash, Data, Document, FontRecord, Raster } from './designed';
export interface Issue { reasonCode: string; reason: string; where: string; technical?: string; schemaPath?: string }
/** Extensions of the existing RFC 7807 body, never a second error envelope. */
export interface EditorProblemExtensions { issues?: Issue[]; currentRevision?: number; requestId?: string }
export type EditorProblem = ApiProblem & EditorProblemExtensions;
export interface DocumentRow { id: string; name: string; revision: number; thumbnailUrl?: string }
/** id echoes document.id (portable manifest identity), NOT the engine's local library UUID.
 * Create/duplicate are private revision 0; only explicit Save publishes revision 1. */
export interface DocumentResource { id: string; document: Document; revision: number }
export interface DocumentCreate { document: Document }
/** Revision is a quoted decimal If-Match header, e.g. "4", not a second body field. */
export interface RevisionHeaders { 'If-Match': string }
export interface NameRequest { name: string }
export interface Deleted { id: string }
export interface LibraryRowBase { id: string; name: string; revision: number; warnings: Issue[]; thumbnailUrl?: string; usedInRundownItems: number }
export type LibraryRow = (LibraryRowBase & { kind: 'designed'; documentId: string }) | (LibraryRowBase & { kind: 'coded' });
export interface CodedMetadata { name: string; defaults: Record<string, unknown>; thumbnail?: { kind: 'asset'; hash: ContentHash } | { kind: 'capture'; captureId: string } }
export interface PortableFile { /** Validated relative archive path, never a host path. */ path: string; bytesBase64: string }
export interface FolderImport { kind: 'folder'; files: PortableFile[] }
/** Transport contract, not a JSON body. One binary multipart part named file. */
export interface MultipartFile { file: Blob }
/** Multipart file plus one explicit true/false redistributionConfirmed text part. */
export interface FontUpload { file: Blob; redistributionConfirmed: boolean }
export interface ImportResult { rows: LibraryRow[]; issues: Issue[] }
export type ChecklistStatus = 'pending' | 'pass' | 'warning' | 'fail';
export interface ExportChecklist { manifestValid: ChecklistStatus; noExternalDependencies: ChecklistStatus; thumbnailRendered: ChecklistStatus; fontEmbedding: ChecklistStatus }
/** Saved authoritative revision only (>=1); draftHash/editSequence are deliberately absent.
 * E refuses private revision 0 or a stale saved revision rather than exporting an unsaved draft. */
export interface ExportPrepare { documentRevision: number; requestId: string; allowFontFallback: boolean }
export interface ArchiveArtifact { artifactId: string; hash: ContentHash; byteLength: number; mediaType: 'application/zip'; downloadUrl: string }
export interface ExportPreparation { jobId: string; documentId: string; documentRevision: number; requestId: string; checklist: ExportChecklist; issues: Issue[]; artifact?: ArchiveArtifact }
export interface CodedExportPrepare { graphicRevision: number; requestId: string; allowFontFallback: boolean }
export interface CodedExportPreparation { jobId: string; graphicId: string; graphicRevision: number; requestId: string; checklist: ExportChecklist; issues: Issue[]; artifact?: ArchiveArtifact }
export type ExportState = ExportPreparation | CodedExportPreparation;
/** Folder export is a local shell materialization of a validated engine ZIP artifact.
 * A user-selected destination stays in the shell; no engine destination-path API exists. */
export interface FolderExportIntent { artifactId: string }
export interface LocationResource { resourceId: string }
/** Editor intent. M5-E resolves the resource locally, then calls existing reveal_path(path).
 * This does NOT claim reveal_path already accepts resourceId or expose an HTTP host path. */
export interface RevealIntent { resourceId: string }
export const REVEAL_SHELL_COMMAND = 'reveal_path';
export interface UploadedAsset { hash: ContentHash; asset: Asset }
/** documentRevision is the saved base (0 for a private new/duplicate); editSequence increases
 * monotonically per lease. A gesture never publishes. E validates the WHOLE draft and computes
 * draftHash from its canonical bytes; callers do not supply a trusted hash on load. */
export interface PreviewIdentity { leaseId: string; documentRevision: number; requestId: string; editSequence: number }
export interface PreviewDraftIdentity extends PreviewIdentity { draftHash: ContentHash }
export type PreviewSourceKind = 'designed' | 'coded';
/** For Coded leases documentRevision is the metadata base revision, not a Designed document.
 * graphicVersion pins unchanged immutable code. E hashes that version + canonical metadata. */
export type PreviewStart = { documentRevision: number; requestId: string; editSequence: number; raster: Raster } & (
  | { sourceKind: 'designed'; documentId: string }
  | { sourceKind: 'coded'; graphicId: string; graphicVersion: ContentHash }
);
export type CodedPlayTarget = { segment: 'in' | 'out'; step?: never } | { segment: 'step'; /** One-based manifest Step index, validated by E. */ step: number };
export type PreviewCommand = PreviewIdentity & (
  | { kind: 'load'; document: Document }
  | { kind: 'loadCoded'; graphicId: string; graphicVersion: ContentHash; metadata: CodedMetadata }
  | (PreviewDraftIdentity & { kind: 'playCoded'; target: CodedPlayTarget })
  | (PreviewDraftIdentity & { kind: 'captureCurrent'; format: 'png' })
  // Lifecycle operations must also work before a draft has loaded successfully.
  | { kind: 'renew'; draftHash?: ContentHash }
  | { kind: 'stop'; draftHash?: ContentHash }
  | ({ draftHash: ContentHash } & (
    // Designed-only operations: E rejects them against a Coded lease, rather than inventing
    // arbitrary seek/pause/loop fidelity for third-party code.
    | { kind: 'seek'; segmentId: string; timeMs: number }
    | { kind: 'play'; segmentId: string }
    | { kind: 'pause' }
    | { kind: 'loop'; enabled: boolean }
    | { kind: 'setData'; data: Data }
    /** Preview-only eye filtering; never changes clean capture, thumbnail or publication. */
    | { kind: 'setPresentation'; hiddenElementIds: string[] }
    /** clean ignores private eye filtering; reference/handles never enter runtime pixels. */
    | { kind: 'capture'; format: 'png'; segmentId: string; timeMs: number; clean: boolean }
  ))
);
/** Safe editor-only diagnostic text, never raw OS/page errors, paths or program recovery state. */
export interface EditorFailure { readonly reasonCode: string; readonly reason: string }
export interface EditorHealth { readonly rssBytes: number; readonly capFps: number; readonly cefVersion: string; readonly gpu?: string; readonly priority: string; readonly lagMs?: number; readonly lastFailure?: EditorFailure }
export type PreviewStatus = PreviewIdentity & { sourceKind: PreviewSourceKind; health?: EditorHealth } & (
  | { state: 'starting'; draftHash?: ContentHash }
  | { state: 'failed'; draftHash?: ContentHash; issues: Issue[] }
  | { state: 'running'; draftHash: ContentHash; segmentId?: string; timeMs: number; paused: boolean; loop: boolean }
  | { state: 'stopped'; draftHash?: ContentHash }
);
export interface FrameIdentity extends PreviewDraftIdentity {
  /** Coded segmentId is loaded/in/step:N/out; timeMs is elapsed host-control time, NOT an
   * internal coded timeline. captureCurrent observes a fresh paint, never seeks it. */
  sourceKind: PreviewSourceKind; frameSeq: number; segmentId: string; timeMs: number; raster: Raster;
}
/** ADR0145: exact WebSocket TEXT credit, initially and after presenting/dropping the prior frame.
 * Lifecycle/no_signal stays on existing events, not this picture stream. */
export const EDITOR_FRAME_CREDIT = 'next';
/** Maximum decoded inline JPEG bytes; E/U1 validate before decoding. */
export const MAX_EDITOR_JPEG_BYTES = 4 * 1024 * 1024;
/** Maximum UTF-8 bytes for the whole JSON WebSocket TEXT message, including metadata. */
export const MAX_EDITOR_FRAME_TEXT_BYTES = 6 * 1024 * 1024;
/** One JSON WebSocket TEXT message per picture, no separate binary header/payload. */
export interface MonitorFrame extends FrameIdentity {
  mediaType: 'image/jpeg';
  /** Bounded inline data:image/jpeg;base64,... only; never a host/fetch URL or browser objectURL.
   * At most one newest relay cell plus one in-flight frame per viewer, no backlog.
   * E/U1 enforce prefix/media/length limits; this string type is not a decoder. */
  frameUrl: string;
}
/** PNG bytes remain a separate binary download, never the monitor's base64 JSON wire. */
export interface CaptureResult extends FrameIdentity { mediaType: 'image/png'; hash: ContentHash; clean: boolean; captureId: string; downloadUrl: string }
/** Same rev/epoch/kind/payload envelope as http::events::EventFrame.
 * TODO(M5-E): integrate existing events; see STATUS.md. Preview payload includes draft identity. */
export type EditorEvent = { rev: number; epoch: string } & (
  | { kind: 'editorDocument'; payload: DocumentResource }
  | { kind: 'editorLibrary'; payload: { rows: LibraryRow[] } }
  | { kind: 'editorPreview'; payload: PreviewStatus }
);
export interface RouteDescriptor {
  method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE'; path: `/api/v1/editor/${string}`;
  transport: 'http' | 'websocket';
  ifMatch: boolean; contentType: 'none' | 'application/json' | 'multipart/form-data';
  request: string; response: string;
}
export const editorRoutes = {
  documentsList: { method: 'GET', path: '/api/v1/editor/documents', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'DocumentRow[]' },
  documentCreate: { method: 'POST', path: '/api/v1/editor/documents', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'DocumentCreate', response: 'DocumentResource' },
  documentGet: { method: 'GET', path: '/api/v1/editor/documents/{id}', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'DocumentResource' },
  documentSave: { method: 'PUT', path: '/api/v1/editor/documents/{id}', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'Document', response: 'DocumentResource' },
  documentDuplicate: { method: 'POST', path: '/api/v1/editor/documents/{id}/duplicate', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'NameRequest', response: 'DocumentResource' },
  documentRename: { method: 'PATCH', path: '/api/v1/editor/documents/{id}/name', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'NameRequest', response: 'DocumentResource' },
  documentDelete: { method: 'DELETE', path: '/api/v1/editor/documents/{id}', transport: 'http', ifMatch: true, contentType: 'none', request: 'none', response: 'Deleted' },
  libraryList: { method: 'GET', path: '/api/v1/editor/library', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'LibraryRow[]' },
  libraryDuplicate: { method: 'POST', path: '/api/v1/editor/library/{id}/duplicate', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'NameRequest', response: 'LibraryRow' },
  libraryRename: { method: 'PATCH', path: '/api/v1/editor/library/{id}/name', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'NameRequest', response: 'LibraryRow' },
  libraryDelete: { method: 'DELETE', path: '/api/v1/editor/library/{id}', transport: 'http', ifMatch: true, contentType: 'none', request: 'none', response: 'Deleted' },
  codedMetadataSave: { method: 'PUT', path: '/api/v1/editor/library/{id}/metadata', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'CodedMetadata', response: 'LibraryRow' },
  libraryLocation: { method: 'GET', path: '/api/v1/editor/library/{id}/location', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'LocationResource' },
  importZip: { method: 'POST', path: '/api/v1/editor/import/zip', transport: 'http', ifMatch: false, contentType: 'multipart/form-data', request: 'MultipartFile', response: 'ImportResult' },
  importFolder: { method: 'POST', path: '/api/v1/editor/import/folder', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'FolderImport', response: 'ImportResult' },
  exportPrepare: { method: 'POST', path: '/api/v1/editor/documents/{id}/export', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'ExportPrepare', response: 'ExportPreparation' },
  exportState: { method: 'GET', path: '/api/v1/editor/exports/{jobId}', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'ExportState' },
  artifactDownload: { method: 'GET', path: '/api/v1/editor/artifacts/{artifactId}', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'ZIP' },
  previewStart: { method: 'POST', path: '/api/v1/editor/preview/leases', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewStart', response: 'PreviewStatus' },
  previewState: { method: 'GET', path: '/api/v1/editor/preview/leases/{leaseId}', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'PreviewStatus' },
  previewStop: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/stop', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:stop', response: 'PreviewStatus' },
  previewLoad: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/load', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:load', response: 'PreviewStatus' },
  previewSeek: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/seek', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:seek', response: 'PreviewStatus' },
  previewPlay: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/play', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:play', response: 'PreviewStatus' },
  previewPause: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/pause', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:pause', response: 'PreviewStatus' },
  previewLoop: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/loop', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:loop', response: 'PreviewStatus' },
  previewSetData: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/data', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:setData', response: 'PreviewStatus' },
  previewCapture: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/capture', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:capture', response: 'CaptureResult' },
  fontsList: { method: 'GET', path: '/api/v1/editor/fonts', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'FontRecord[]' },
  fontUpload: { method: 'POST', path: '/api/v1/editor/fonts', transport: 'http', ifMatch: false, contentType: 'multipart/form-data', request: 'FontUpload', response: 'FontRecord' },
  assetUpload: { method: 'POST', path: '/api/v1/editor/assets', transport: 'http', ifMatch: false, contentType: 'multipart/form-data', request: 'MultipartFile', response: 'UploadedAsset' },
  previewRenew: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/renew', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:renew', response: 'PreviewStatus' },
  previewFrames: { method: 'GET', path: '/api/v1/editor/preview/leases/{leaseId}/frames', transport: 'websocket', ifMatch: false, contentType: 'none', request: 'none', response: 'MonitorFrame' },
  captureDownload: { method: 'GET', path: '/api/v1/editor/captures/{captureId}', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'PNG' },
  codedExportPrepare: { method: 'POST', path: '/api/v1/editor/library/{id}/export', transport: 'http', ifMatch: true, contentType: 'application/json', request: 'CodedExportPrepare', response: 'CodedExportPreparation' },
  previewLoadCoded: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/load-coded', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:loadCoded', response: 'PreviewStatus' },
  previewPlayCoded: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/play-coded', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:playCoded', response: 'PreviewStatus' },
  previewCaptureCurrent: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/capture-current', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:captureCurrent', response: 'CaptureResult' },
  referenceUpload: { method: 'POST', path: '/api/v1/editor/references', transport: 'http', ifMatch: false, contentType: 'multipart/form-data', request: 'MultipartFile', response: 'UploadedAsset' },
  referenceDownload: { method: 'GET', path: '/api/v1/editor/references/{hash}', transport: 'http', ifMatch: false, contentType: 'none', request: 'none', response: 'PNG' },
  previewPresentation: { method: 'POST', path: '/api/v1/editor/preview/leases/{leaseId}/presentation', transport: 'http', ifMatch: false, contentType: 'application/json', request: 'PreviewCommand:setPresentation', response: 'PreviewStatus' },
} as const satisfies Record<string, RouteDescriptor>;

interface WireTypes {
  none: undefined; Document: Document; DocumentCreate: DocumentCreate; DocumentResource: DocumentResource;
  'DocumentRow[]': DocumentRow[]; NameRequest: NameRequest; Deleted: Deleted; LibraryRow: LibraryRow;
  'LibraryRow[]': LibraryRow[]; CodedMetadata: CodedMetadata; LocationResource: LocationResource;
  MultipartFile: MultipartFile; FontUpload: FontUpload; FolderImport: FolderImport; ImportResult: ImportResult;
  ExportPrepare: ExportPrepare; ExportPreparation: ExportPreparation; ZIP: Blob; PreviewStart: PreviewStart;
  PreviewStatus: PreviewStatus; CaptureResult: CaptureResult; 'FontRecord[]': FontRecord[];
  FontRecord: FontRecord; UploadedAsset: UploadedAsset; PNG: Blob; MonitorFrame: MonitorFrame;
  CodedExportPrepare: CodedExportPrepare; CodedExportPreparation: CodedExportPreparation; ExportState: ExportState;
}
type ResolveWire<T extends string> = T extends `PreviewCommand:${infer K}` ? Extract<PreviewCommand, { kind: K }> : T extends keyof WireTypes ? WireTypes[T] : never;
export type EditorRoute = keyof typeof editorRoutes;
export type EditorRequest<R extends EditorRoute> = ResolveWire<(typeof editorRoutes)[R]['request']>;
export type EditorResponse<R extends EditorRoute> = ResolveWire<(typeof editorRoutes)[R]['response']>;
