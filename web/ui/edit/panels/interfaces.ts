// Local U2 adapters extend, never rewrite, the frozen A0 panel seam. U1 supplies
// these explicitly. No approved native capability is assumed by an absent adapter.
import type { FolderExportIntent, RevealIntent } from '../../../shared/editor-api';
import type { EditorResult, ImportExportDialogsProps, LibraryPaneProps } from '../../../shared/editor-ui';
import type { RegisterSaveGuard } from '../fields/links';
import type { Document } from '../../../shared/designed';
export interface GuardProps {
  registerSaveGuard?: RegisterSaveGuard;
  onPendingChange?(pending: boolean): void;
}
export interface NativeEditorService {
  available: boolean;
  reveal(intent: RevealIntent, signal: AbortSignal): Promise<EditorResult<void>>;
  materialize(intent: FolderExportIntent, signal: AbortSignal): Promise<EditorResult<void>>;
}
export interface ExportContext { dirty: boolean; revision: number }
export type TransferProps = ImportExportDialogsProps & {
  exportContext?: ExportContext; native?: NativeEditorService; onSaveFirst?(): void;
};
export type LibraryProps = LibraryPaneProps & { native?: NativeEditorService; raster?: Document['raster'] };
