// Frozen U1/U2 types only. No component, Svelte store, HTTP client or successful placeholder.
import type { Data, Document } from './designed';
import type { LibraryGraphic } from '../ui/lib/types';
import type {
  CodedMetadata, EditorProblem, EditorRequest, EditorResponse, EditorRoute, ExportState,
  Issue, LibraryRow, PreviewCommand, PreviewStatus, RevisionHeaders, editorRoutes,
} from './editor-api';

export interface DraftContext { document: Document; documentRevision: number; editSequence: number; dirty: boolean }
export interface DocumentChange { transactionId: string; coalesce?: boolean }
export interface EditorSelection {
  /** Local stable library UUID; never assumed equal to documentId. */
  libraryGraphicId?: string;
  /** Portable Document.id, used for document routes. */
  documentId?: string;
  elementIds: string[]; segmentId?: string; fieldId?: string;
}
export interface SelectionProps { selection: EditorSelection; onSelectionChange(next: EditorSelection): void }
export type EditorResult<T> = { ok: true; value: T } | { ok: false; error: EditorProblem };

type RoutePath<R extends EditorRoute> = (typeof editorRoutes)[R]['path'];
type PathKeys<P extends string> = P extends `${string}{${infer Key}}${infer Tail}` ? Key | PathKeys<Tail> : never;
export type EditorServiceInput<R extends EditorRoute> =
  ([PathKeys<RoutePath<R>>] extends [never] ? { params?: never } : { params: Record<PathKeys<RoutePath<R>>, string> }) &
  ((typeof editorRoutes)[R]['ifMatch'] extends true ? { headers: RevisionHeaders } : { headers?: never }) &
  (EditorRequest<R> extends undefined ? { body?: never } : { body: EditorRequest<R> }) &
  { signal?: AbortSignal };
type ServiceOutput<R extends EditorRoute> = (typeof editorRoutes)[R]['transport'] extends 'websocket'
  ? AsyncIterable<EditorResponse<R>> : EditorResponse<R>;
/** U1 implements this single adapter using the existing API/error handling. Binary downloads
 * remain Blob; previewFrames is a cancellable AsyncIterable, not a one-frame HTTP response.
 * ADR0145: previewFrames sends exact TEXT `next` credit initially, then only after its consumer
 * completes presenting or dropping the prior yielded frame; never eagerly prefetch/queue frames.
 * Lifecycle/no_signal remains on existing events, not the frame WebSocket. */
export type EditorService = { [R in EditorRoute]: (input: EditorServiceInput<R>) => Promise<EditorResult<ServiceOutput<R>>> };

export interface DraftPanelProps extends SelectionProps {
  draft: DraftContext; service: EditorService; data: Data; preview: PreviewStatus | undefined;
  /** One undo transaction. Coalesce repeated drag updates with the same transactionId.
   * Never Save or publish here; only explicit Save through U1 may publish. */
  onDocumentChange(next: Document, change: DocumentChange): void;
  /** Test data only, never rewrites field defaults. */
  onPreviewData(next: Data): void;
  onPreviewCommand(command: PreviewCommand): void;
}
// U2 exports these components from edit/panels/index.ts; A0 supplies only their props.
export interface LibraryPaneProps extends SelectionProps { rows: LibraryRow[]; service: EditorService }
export type DataFieldsPaneProps = DraftPanelProps;
export type TimelinePaneProps = DraftPanelProps;
export type CodedPreviewCommand = Extract<PreviewCommand, { kind: 'loadCoded' | 'playCoded' | 'captureCurrent' | 'renew' | 'stop' }>;
export interface CodedPaneProps extends SelectionProps {
  graphic: Extract<LibraryRow, { kind: 'coded' }>; metadata: CodedMetadata; service: EditorService;
  /** U1 fetches existing ROUTES.libraryGraphic; reuse its real schema/stepCount/current hash. */
  detail: LibraryGraphic;
  preview: (PreviewStatus & { sourceKind: 'coded' }) | undefined;
  /** One unsaved metadata transaction, not a Designed document edit or an implicit Save. */
  onCodedMetadataChange(next: CodedMetadata, change: DocumentChange): void;
  /** Coded cannot seek/pause/loop; E also rejects those against a coded lease. */
  onPreviewCommand(command: CodedPreviewCommand): void;
}
export interface ImportExportDialogsProps extends SelectionProps {
  service: EditorService; exportState?: ExportState; issues: Issue[];
  onLibraryChange(rows: LibraryRow[]): void;
}
