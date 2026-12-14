// Additive U1 shell seam. Never extend the frozen shared editor-ui contract here.
import type { Component } from 'svelte';
import type { CodedPaneProps, DataFieldsPaneProps, ImportExportDialogsProps, LibraryPaneProps, TimelinePaneProps } from '../../shared/editor-ui';
import type {CanvasPoint,EditorScrubPoint} from './canvas/evaluation';
import type {FormatLinkImpact,LinkImpactService} from './model/link-impact';
export type SaveGuard = () => Promise<boolean>;
export type RegisterSaveGuard = (guard: SaveGuard) => () => void;
export const SAVE_GUARD_CONTEXT = 'noplayout.edit.registerSaveGuard';
export type FieldsCompositionProps = DataFieldsPaneProps & { linkService?:LinkImpactService; registerSaveGuard?: RegisterSaveGuard; onPendingChange?(pending: boolean): void };
export type TimelineCompositionProps = TimelinePaneProps & {scrubPoint?:CanvasPoint;onScrubPoint?(point:EditorScrubPoint):void};
export type TransferCompositionProps = ImportExportDialogsProps & {
  exportContext?: { dirty: boolean; revision: number };
  onSaveFirst?(): void;
  // E's approved native bridge is deliberately absent. U2 owns its service type.
  native?: undefined;
};
export type Panels = Partial<{
  LibraryPane: Component<LibraryPaneProps>;
  DataFieldsPane: Component<FieldsCompositionProps>;
  TimelinePane: Component<TimelineCompositionProps>;
  CodedPane: Component<CodedPaneProps>;
  ImportExportDialogs: Component<TransferCompositionProps>;
  formatLinkImpact:FormatLinkImpact;
}>;
