// Local U2 adapters extend, never rewrite, the frozen A0 panel seam. U1 supplies
// these explicitly. No approved native capability is assumed by an absent adapter.
import type { FolderExportIntent, RevealIntent } from '../../../shared/editor-api';
import type { CodedPaneProps, DataFieldsPaneProps, EditorResult, ImportExportDialogsProps, LibraryPaneProps, TimelinePaneProps } from '../../../shared/editor-ui';
import type { RegisterSaveGuard } from '../composition';
import type { CanvasPoint, EditorScrubPoint } from '../canvas/evaluation';
import type { LinkedUse, LinkImpactService } from '../fields/links';
import type { IssuesSource } from '../transfer/model';
import type { Document, FontRecord } from '../../../shared/designed';
export interface GuardProps {
  registerSaveGuard?: RegisterSaveGuard;
  onPendingChange?(pending: boolean): void;
}
export type FieldsProps = DataFieldsPaneProps & GuardProps & { linkService?: LinkImpactService };
export type TimelineProps = TimelinePaneProps & GuardProps & { scrubPoint?: CanvasPoint; onScrubPoint?(point: EditorScrubPoint): void };
export type CodedProps = CodedPaneProps & GuardProps & { linkedUses?: LinkedUse[] };
export interface NativeEditorService {
  available: boolean;
  folderExportAvailable: boolean;
  reveal(intent: RevealIntent, signal: AbortSignal): Promise<EditorResult<void>>;
  // D12b shell options extend the LOCAL adapter only; frozen A0 intent is unchanged.
  materialize(intent: FolderExportIntent & { fileName: string; zip: boolean; byteLength: number }, signal: AbortSignal, onPhase?: (phase: 'choosing'|'writing') => void): Promise<EditorResult<void>>;
}
export interface ExportContext { dirty: boolean; revision: number }
export type TransferProps = ImportExportDialogsProps & {
  exportContext?: ExportContext; native?: NativeEditorService; onSaveFirst?(): void; issueSource?: IssuesSource;
  statusInDialog?: boolean;
  libraryHeader?: boolean;
};
export type LibraryProps = LibraryPaneProps & { native?: NativeEditorService; raster?: Document['raster']; fonts?: FontRecord[]; onImportFont?():void };
